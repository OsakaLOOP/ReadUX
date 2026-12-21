"""教师、表征预训练和任务蒸馏共用训练调度与轨迹记录。"""
import argparse
from collections import Counter, defaultdict
import copy
import json
import math
from pathlib import Path
import random
import re
from time import perf_counter

import numpy as np
from scipy.optimize import minimize_scalar
from scipy.special import logsumexp
import torch
import torch.nn.functional as F
from sklearn.metrics import f1_score
from dataset import write
from infer_teacher_soft import Teacher, DEVICE, BF16, batches, move, forward, words
from model import Student

LAYER_RE = re.compile(r"(?:^|\.)(?:layers|layer)\.(\d+)\.")


class ModelEMA:
    """维护学生模型参数的指数滑动平均，消除 epoch 间验证震荡。"""

    def __init__(self, model, decay=0.996):
        self.decay = float(decay)
        self.shadow = {
            k: v.detach().float().clone()
            for k, v in model.state_dict().items()
            if not k.startswith("projections.") and v.is_floating_point()
        }
        self.updates = 0

    @torch.no_grad()
    def update(self, model):
        self.updates += 1
        d = min(self.decay, (1.0 + self.updates) / (10.0 + self.updates))
        for k, v in model.state_dict().items():
            if k in self.shadow:
                self.shadow[k].mul_(d).add_(v.detach().float(), alpha=1.0 - d)

    def apply_to(self, model):
        backup = {}
        state = model.state_dict()
        for k, sv in self.shadow.items():
            if k in state:
                backup[k] = state[k].detach().clone()
                state[k].copy_(sv.to(dtype=state[k].dtype, device=state[k].device))
        return backup

    @staticmethod
    def restore(model, backup):
        state = model.state_dict()
        for k, bv in backup.items():
            state[k].copy_(bv)


def arguments(name):
    teacher = name == "teacher"
    p = argparse.ArgumentParser()
    p.add_argument("data", type=Path)
    p.add_argument("out", type=Path)
    p.add_argument("--batch", type=int, default=32 if teacher else 192)
    p.add_argument("--tokens", type=int, default=4096 if teacher else 16384)
    p.add_argument("--workers", type=int, default=0)
    p.add_argument("--epochs", type=int, default={"teacher": 12, "student": 22, "pretrain": 3, "cache": 1}[name])
    p.add_argument("--lr", type=float)
    p.add_argument("--head-lr", type=float)
    p.add_argument("--llrd", type=float, default=None, help="分层学习率衰减系数（教师默认 0.92，路线 A 默认 0.92）")
    p.add_argument("--warmup-epochs", type=int, default=2, help="路线 A 阶段一冻结主干预热轮数")
    p.add_argument("--polish-epochs", type=int, default=0 if teacher else 2, help="阶段三低 LR 校准精修轮数")
    p.add_argument("--polish-lr", type=float, default=1.5e-5, help="阶段三主干学习率")
    p.add_argument("--polish-kl", type=float, default=0.2, help="阶段三无标池防遗忘 KL 系数")
    p.add_argument("--ema-decay", type=float, default=0.0 if teacher else 0.996, help="学生权重 EMA 衰减（0 关闭）")
    p.add_argument("--patience", type=int, default=3 if teacher else 0, help="验证集早停容忍轮数（0 关闭）")
    p.add_argument("--teacher-structure", action="store_true", help="给教师启用 upos/deprel/quote_depth 残差")
    p.add_argument("--sense-head", choices=["mlp", "swiglu"], default="mlp" if teacher else "swiglu")
    p.add_argument("--dropout", type=float, default=None, help="覆盖编码器 dropout")
    p.add_argument("--select", choices=["val_loss", "composite", "macro_f1_supported"], default="composite")
    p.add_argument("--focal-gamma", type=float, default=0.0)
    p.add_argument("--label-smoothing", type=float, default=0.05 if teacher else 0.03)
    p.add_argument("--head-dropout", type=float, default=0.0 if name == "teacher" else 0.10, help="学生训练期随机用 CLS 替换 head 向量，增强上游依存误挂鲁棒性")
    p.add_argument("--temperature", type=float, default=2.0)
    p.add_argument("--kd-mode", choices=["kl", "dkd"], default="dkd")
    p.add_argument("--dkd-alpha", type=float, default=1.0)
    p.add_argument("--dkd-beta", type=float, default=2.5)
    p.add_argument("--no-conf-weight", action="store_true", help="关闭无标池教师熵置信度加权")
    p.add_argument("--labelled-kl-weight", type=float, default=0.3, help="有标样本上的 KL 权重缩放")
    p.add_argument("--pool-balance", action="store_true", help="对无标池稀有活跃类别做轻度过采样")
    p.add_argument("--max-slot-weight-ratio", type=float, default=2.5, help="同词条各有效槽位逆频后的最大有效总权重比")
    p.add_argument("--max-slot-upweight", type=float, default=2.5, help="单个低频槽位逆频上调的单样本权重上限")
    p.add_argument("--no-pool-slot-balance", action="store_true", help="关闭无标池按教师预测槽位的逆频加权")
    p.add_argument("--kl", type=float, default=1.0)
    p.add_argument("--align", type=float, default=0.2)
    p.add_argument("--supervision", type=float, default=0.8)
    p.add_argument("--compile", action="store_true")
    p.add_argument("--resume", action="store_true")
    p.add_argument("--save-resume", type=int, default=0)
    p.add_argument("--log-every", type=int, default=10)
    p.add_argument("--align-mode", choices=["full_words", "point_span"], default="full_words")
    p.add_argument("--ensemble", action="store_true", help="extract_teacher_cache 使用多教师集成软标签")
    args = p.parse_args()
    torch.manual_seed(42)
    meta = json.loads((args.out / "corpus.json").read_text("utf8"))
    return args, meta


def load(path):
    return torch.load(path, map_location="cpu", mmap=True, weights_only=True)


def is_head_or_structure_param(name):
    if name.startswith(("heads.", "projection.", "projections.", "pos.", "dep.", "depth.", "structure.")):
        return True
    return any(tok in name for tok in (".pos.", ".dep.", ".depth.", ".structure."))


def infer_num_layers(model):
    enc = getattr(model, "encoder", None)
    if enc is None:
        return 1
    if hasattr(enc, "base") and hasattr(enc.base, "layers"):
        return len(enc.base.layers)
    if hasattr(enc, "config") and hasattr(enc.config, "num_hidden_layers"):
        return int(enc.config.num_hidden_layers)
    if hasattr(enc, "layers"):
        return len(enc.layers)
    max_idx = -1
    for name, _ in model.named_parameters():
        m = LAYER_RE.search(name)
        if m:
            max_idx = max(max_idx, int(m.group(1)))
    return max_idx + 1 if max_idx >= 0 else 1


def parameter_layer_index(name, num_layers):
    m = LAYER_RE.search(name)
    if m:
        return int(m.group(1)) + 1
    lower = name.lower()
    if "embedding" in lower or ".word." in lower or ".project." in lower:
        return 0
    return num_layers


def optimizer(model, lr, head_lr, llrd=1.0):
    embed = {m.weight for m in model.modules() if isinstance(m, torch.nn.Embedding)}
    num_layers = infer_num_layers(model)
    groups = {}
    for name, param in model.named_parameters():
        if not param.requires_grad:
            continue
        if is_head_or_structure_param(name):
            rate = head_lr
        elif llrd is not None and llrd < 1.0 and num_layers > 1:
            layer_idx = parameter_layer_index(name, num_layers)
            depth_from_top = max(0, num_layers - layer_idx)
            rate = lr * (llrd ** depth_from_top)
        else:
            rate = lr
        decay = 0.0 if param.ndim == 1 or param in embed else 0.01
        groups.setdefault((round(rate, 12), decay), []).append(param)
    return torch.optim.AdamW(
        [dict(params=v, lr=r, weight_decay=d) for (r, d), v in groups.items()],
        fused=DEVICE == "cuda",
    )


def weights(rows, keys, max_eff_ratio=2.5, max_upweight=2.5, min_support_for_floor=5):
    """按词条内槽位频次做双向逆频平衡：
    1. 放弃对合成与定向补样的权重歧视；
    2. 先对低频槽位温和上调（上限 max_upweight），再压低超饱和多数类，
       严格保证同词条有效槽位（样本数 >= min_support_for_floor）的有效总权重比 <= max_eff_ratio；
    3. 按词条内样本均权归一化至 1.0，保持词条间总梯度平衡。
    """
    counts = Counter()
    for r in rows:
        counts[r["gold"]] += row_quality_weight(r)
    by_cat = defaultdict(list)
    for key, n in counts.items():
        by_cat[key.split("::", 1)[0]].append((key, float(n)))

    result = {}
    ratio_cap = max(1.0, float(max_eff_ratio))
    up_cap = max(1.0, float(max_upweight))
    for cat, items in by_cat.items():
        if len(items) <= 1:
            for key, _ in items:
                result[key] = 1.0
            continue
        peak = max(n for _, n in items)
        raw_w = {key: min(up_cap, (peak / max(n, 1e-6)) ** 0.5) for key, n in items}
        eff = {key: raw_w[key] * n for key, n in items}
        supported = [eff[key] for key, n in items if n >= min_support_for_floor]
        e_ref = min(supported) if supported else min(eff.values())
        e_cap = ratio_cap * e_ref
        for key, n in items:
            if eff[key] > e_cap:
                raw_w[key] = e_cap / max(n, 1e-6)
                eff[key] = e_cap
        total_n = sum(n for _, n in items)
        mean_w = sum(eff.values()) / max(total_n, 1e-6)
        for key, _ in items:
            result[key] = float(raw_w[key] / max(mean_w, 1e-6))
    return result


def row_quality_weight(r):
    # 不对合成例句做质量折减，优先训出可用模型以拉回低频真实样本
    return 1.0


def compute_split_metrics(gold, pred, loss, min_stable_support=5):
    gold_counts = Counter(gold.tolist())
    supported_labels = sorted(gold_counts.keys())
    stable_labels = sorted(k for k, n in gold_counts.items() if n >= min_stable_support)
    f1_supported = float(f1_score(gold, pred, labels=supported_labels, average="macro")) if supported_labels else 0.0
    f1_stable = (
        float(f1_score(gold, pred, labels=stable_labels, average="macro"))
        if stable_labels
        else f1_supported
    )
    return dict(
        macro_f1_supported=f1_supported,
        macro_f1_stable=f1_stable,
        stable_slots=len(stable_labels),
        macro_f1_all=float(f1_score(gold, pred, average="macro")) if len(gold) else 0.0,
        accuracy=float((gold == pred).mean()) if len(gold) else 0.0,
        validation_loss=float(loss.mean()) if len(loss) else 0.0,
    )


def fit_scalar_temperature(logits_list, labels_list):
    """在验证集上拟合教师单标量温度，供多教师集成对齐尺度。"""
    if not logits_list:
        return 1.0
    max_k = max(len(x) for x in logits_list)
    mat = np.full((len(logits_list), max_k), -np.inf, dtype=np.float64)
    for i, arr in enumerate(logits_list):
        mat[i, : len(arr)] = arr
    y = np.array(labels_list, dtype=np.int64)
    sel = mat[np.arange(len(y)), y]

    def nll(t):
        return float((logsumexp(mat / t, axis=1) - sel / t).mean())

    return float(minimize_scalar(nll, bounds=(0.1, 10.0), method="bounded").x)


@torch.no_grad()
def validate(model, data, args, teacher, pad_id=0, audit=None, fit_temp=False):
    model.eval()
    results = []
    audit_ids = []
    raw_logits = []
    raw_labels = []
    for batch in batches(data, args, teacher, shuffle=False, pad_id=pad_id):
        b = move(batch)
        with torch.autocast(DEVICE, dtype=torch.bfloat16, enabled=BF16):
            scores, _ = forward(model, b, teacher)
        p = b["p"]
        pred = scores.argmax(1)
        y = p[:, 5]
        legal = p[:, 7:]
        results.append(torch.stack(
            [legal.gather(1, i[:, None]).flatten() for i in (y, pred)]
            + [F.cross_entropy(scores, y, reduction="none")],
            1,
        ))
        audit_ids.append(p[:, 6].cpu())
        if fit_temp:
            valid = (legal >= 0).cpu()
            sc_cpu = scores.float().cpu()
            y_cpu = y.cpu().tolist()
            for row_s, row_v, yi in zip(sc_cpu, valid, y_cpu):
                n_v = int(row_v.sum().item())
                if n_v >= 2 and 0 <= yi < n_v:
                    raw_logits.append(row_s[:n_v].numpy())
                    raw_labels.append(yi)
    gold, pred, loss = torch.cat(results).cpu().numpy().T
    metrics = compute_split_metrics(gold, pred, loss)
    if fit_temp:
        metrics["val_temperature"] = fit_scalar_temperature(raw_logits, raw_labels)
    if audit is not None:
        ids = torch.cat(audit_ids).numpy().astype(int)
        cross_mask = np.array([
            0 <= idx < len(audit) and audit[idx].get("eval_scope") == "cross_author"
            for idx in ids
        ])
        if cross_mask.any():
            cm = compute_split_metrics(gold[cross_mask], pred[cross_mask], loss[cross_mask])
            metrics["cross_author_n"] = int(cross_mask.sum())
            metrics["cross_author_accuracy"] = cm["accuracy"]
            metrics["cross_author_macro_f1_supported"] = cm["macro_f1_supported"]
            metrics["cross_author_macro_f1_stable"] = cm["macro_f1_stable"]
            metrics["cross_author_loss"] = cm["validation_loss"]
    return metrics


def project_anchors(model, target):
    """为 3 个不同深度的锚点层分别应用独立投影，避免子空间冲突。"""
    if hasattr(model, "projections"):
        if target.ndim == 3 and target.size(1) == len(model.projections):
            return torch.stack(
                [proj(target[:, idx]).float() for idx, proj in enumerate(model.projections)],
                dim=1,
            )
        return model.projections[-1](target).float()
    return model.projection(target).float()


def alignment(model, w, b, compact):
    target = b["target"].float()
    if not compact and target.ndim == 3 and w.ndim == 2:
        target = target[:, -1]
    proj_t = project_anchors(model, target)
    cos_loss = 1.0 - F.cosine_similarity(w, proj_t, dim=-1)
    l1_loss = F.smooth_l1_loss(
        F.normalize(w, dim=-1),
        F.normalize(proj_t, dim=-1),
        reduction="none",
    ).mean(-1)
    loss = cos_loss + 0.2 * l1_loss
    if compact:
        loss = loss.mean(1)
        index = b["pi"]
        counts = torch.zeros_like(b["lengths"]).scatter_add_(0, index, torch.ones_like(index))
    elif loss.ndim == 2:
        loss = loss.mean(1)
        index, counts = b["wi"], b["lengths"]
    else:
        index, counts = b["wi"], b["lengths"]
    return (loss / counts[index]).sum() / len(counts)


def masked_ce_loss(scores, y, valid_mask, label_smoothing=0.0):
    """在合法候选槽位掩码内计算 CE（支持安全 label smoothing，不向 -1e4 填充位泄漏概率）。"""
    if label_smoothing > 0.0:
        log_p = scores.masked_fill(~valid_mask, -1e4).log_softmax(dim=1)
        nll = -log_p.gather(1, y.clamp_min(0)[:, None]).squeeze(1)
        smooth = -(log_p * valid_mask.float()).sum(dim=1) / valid_mask.float().sum(dim=1).clamp_min(1)
        ce = (1.0 - label_smoothing) * nll + label_smoothing * smooth
        if (y < 0).any():
            ce = ce.masked_fill(y < 0, 0.0)
        return ce
    return F.cross_entropy(scores, y, ignore_index=-1, reduction="none")


def compute_kd_per_point(s_logits, t_logits, active_pos, t, kd_mode="dkd", alpha=1.0, beta=2.5):
    """在合法活跃槽位掩码内计算 KL 或解耦知识蒸馏 DKD（TCKD + NCKD）。"""
    s_masked = s_logits.masked_fill(~active_pos, -1e4)
    t_masked = t_logits.masked_fill(~active_pos, -1e4)
    if kd_mode != "dkd":
        return F.kl_div(
            (s_masked / t).log_softmax(1),
            (t_masked / t).softmax(1),
            reduction="none",
        ).sum(dim=1)

    p_t = (t_masked / t).softmax(dim=1)
    p_s = (s_masked / t).softmax(dim=1)
    gt = t_masked.argmax(dim=1)
    pt_gt = p_t.gather(1, gt[:, None]).squeeze(1).clamp(1e-6, 1.0 - 1e-6)
    ps_gt = p_s.gather(1, gt[:, None]).squeeze(1).clamp(1e-6, 1.0 - 1e-6)
    tckd = pt_gt * (pt_gt.log() - ps_gt.log()) + (1.0 - pt_gt) * ((1.0 - pt_gt).log() - (1.0 - ps_gt).log())

    non_gt = active_pos.clone()
    non_gt.scatter_(1, gt[:, None], False)
    has_multi_nt = non_gt.sum(dim=1) >= 2
    if has_multi_nt.any():
        s_nt = s_logits.masked_fill(~non_gt, -1e4)
        t_nt = t_logits.masked_fill(~non_gt, -1e4)
        nckd = F.kl_div(
            (s_nt / t).log_softmax(1),
            (t_nt / t).softmax(1),
            reduction="none",
        ).sum(dim=1) * has_multi_nt.float()
    else:
        nckd = torch.zeros_like(tckd)
    return alpha * tckd + beta * nckd


def objective(
    model,
    b,
    args,
    name,
    quality,
    classes,
    compact,
    active_mask=None,
    student_anchors=False,
    kl_scale_override=None,
    slot_kl_weights=None,
):
    if name == "pretrain":
        states = model.encoder(b["x"], b["mask"], anchors=True)
        target = b["target"].float()
        pairs = zip(states, target.unbind(1)) if target.ndim == 3 else [(states[-1], target)]
        losses = []
        for idx, (h, t) in enumerate(pairs):
            a = words(h, b)
            z = model.projections[min(idx, len(model.projections) - 1)](t).float()
            loss = 1.0 - F.cosine_similarity(a, z) + F.smooth_l1_loss(a, z, reduction="none").mean(1)
            losses.append((loss / b["lengths"][b["wi"]]).sum() / len(b["lengths"]))
        return {"representation": torch.stack(losses).mean()}

    use_anchors = (name == "student") and student_anchors and (not compact) and ("target" in b) and (b["target"].ndim == 3)
    scores, w = forward(model, b, name == "teacher", anchors=use_anchors, compact=compact, head_dropout=getattr(args, "head_dropout", 0.0) if name == "student" else 0.0)
    p = b["p"]
    y = p[:, 5]
    legal = p[:, 7:]
    valid_pos = legal >= 0

    if name == "teacher":
        ce = masked_ce_loss(scores, y, valid_pos, label_smoothing=args.label_smoothing)
        return {"ce": (ce * (1.0 - (-ce).exp()).pow(args.focal_gamma) * classes[p[:, 6]] * quality[p[:, 6]]).mean()}

    ce = masked_ce_loss(scores, y, valid_pos, label_smoothing=args.label_smoothing)
    idx_safe = p[:, 6].clamp_min(0)
    sup_weights = classes[idx_safe] * quality[idx_safe]
    sup_mask = (y >= 0).float()
    sup_loss = (ce * sup_weights * sup_mask).sum() / sup_mask.sum().clamp_min(1.0)

    t = args.temperature
    if active_mask is not None:
        active_pos = valid_pos & active_mask[legal.clamp_min(0)]
    else:
        active_pos = valid_pos
    kl_mask = active_pos.sum(dim=1) >= 2
    if kl_mask.any():
        t_soft = b["soft"].float()
        kd_per_point = compute_kd_per_point(
            scores,
            t_soft,
            active_pos,
            t,
            kd_mode=args.kd_mode,
            alpha=args.dkd_alpha,
            beta=args.dkd_beta,
        )
        point_w = kl_mask.float()
        t_prob1 = t_soft.masked_fill(~active_pos, -1e4).softmax(dim=1)
        if not args.no_conf_weight:
            ent = -(t_prob1 * t_prob1.clamp_min(1e-8).log()).sum(dim=1)
            max_ent = active_pos.sum(dim=1).float().clamp_min(2.0).log()
            conf = (1.0 - ent / max_ent).clamp(0.25, 1.0)
            # 无标池按教师置信度加权；有标样本按 labelled_kl_weight 缩放，避免与硬标签 CE 冲突
            point_w = point_w * torch.where(y >= 0, torch.full_like(conf, args.labelled_kl_weight), conf)
        else:
            point_w = point_w * torch.where(y >= 0, torch.full_like(point_w, args.labelled_kl_weight), torch.ones_like(point_w))
        if slot_kl_weights is not None and not getattr(args, "no_pool_slot_balance", False):
            legal_sw = slot_kl_weights[legal.clamp_min(0)] * active_pos.float()
            bal_w = (t_prob1 * legal_sw).sum(dim=1).clamp(0.35, 2.5)
            point_w = point_w * torch.where(y >= 0, torch.ones_like(bal_w), bal_w)
        kl = (kd_per_point * point_w).sum() / point_w.sum().clamp_min(1e-6)
    else:
        kl = scores.sum() * 0.0

    kl_coef = args.kl if kl_scale_override is None else kl_scale_override
    return dict(
        kl=kl_coef * t * t * kl,
        align=args.align * alignment(model, w, b, compact),
        supervision=args.supervision * sup_loss,
    )


def compute_pool_repeats(shard_rows, active_mask, slot_counts, slots):
    """按句内最稀有活跃类别计算轻度重复次数（1~3），缓解无标池多数助词淹没稀有类。"""
    if not shard_rows or active_mask is None:
        return None
    active_ids = set(torch.nonzero(active_mask, as_tuple=False).flatten().tolist())
    if not active_ids:
        return None
    cat_counts = Counter()
    for k, n in slot_counts.items():
        cat_counts[k.split("::", 1)[0]] += n
    if not cat_counts:
        return None
    median_cat = float(np.median(list(cat_counts.values())))
    slot_to_cat = [k.split("::", 1)[0] for k in slots]

    repeats = []
    for row in shard_rows:
        pts = row[4]
        legal = pts[:, 7:].tolist()
        min_count = None
        for opts in legal:
            act = [o for o in opts if o >= 0 and o in active_ids]
            if len(act) >= 2:
                c = cat_counts.get(slot_to_cat[act[0]], median_cat)
                min_count = c if min_count is None else min(min_count, c)
        if min_count is None:
            repeats.append(1)
        elif min_count < 0.35 * median_cat:
            repeats.append(3)
        elif min_count < 0.70 * median_cat:
            repeats.append(2)
        else:
            repeats.append(1)
    return repeats


def select_score(metrics, pre, criterion):
    if pre:
        return -metrics["loss"]
    if criterion == "val_loss":
        return -metrics["validation_loss"]
    if criterion == "composite":
        return 0.5 * metrics["macro_f1_stable"] + 0.5 * metrics["accuracy"] - 0.1 * metrics["validation_loss"]
    return metrics["macro_f1_supported"]


def lr_schedule(progress, warmup_frac=0.09, min_ratio=0.10):
    if progress < warmup_frac:
        return max(1e-4, progress / max(1e-6, warmup_frac))
    cosine = 0.5 * (1.0 + math.cos(math.pi * (progress - warmup_frac) / max(1e-6, 1.0 - warmup_frac)))
    return min_ratio + (1.0 - min_ratio) * cosine


def strip_training_only_weights(state_dict):
    return {
        k: v for k, v in state_dict.items()
        if not k.startswith("projection.") and not k.startswith("projections.")
    }


def train(name):
    args, meta = arguments(name)
    teacher, pre = name == "teacher", name == "pretrain"
    out = args.out
    shared = out.parent if meta.get("shared") else out
    stats = meta["stats"]
    pool = stats["pool"]["files"] if (not teacher and "pool" in stats) else []
    compact = not teacher and (shared / "cache_mode.txt").read_text("utf8") == "point_span"
    if pre and (not pool or compact or meta["modern"]):
        print("当前配置直接进入任务蒸馏")
        return

    pad_id = int(meta.get("teacher_pad_id", 0) if teacher else meta.get("student_pad_id", 0))
    teacher_dim = int(meta.get("teacher_hidden_size", 768))
    same_family_modern = bool(meta.get("modern")) and ("modernbert" in meta.get("backbone", "").lower())

    shards = {}

    def read(files, cached=False):
        result = []
        for f in files:
            path = shared / (("soft-" if cached else "") + f)
            if path not in shards:
                items = load(path)
                if meta.get("shared"):
                    items = [(r[-2], r[-1][:len(r[1])], *r[2:-2]) for r in items]
                else:
                    items = [r[:7 if cached else 5] for r in items]
                shards[path] = items
            result.extend(shards[path])
        return result

    labelled = read(stats["train"]["files"], not teacher)
    val = read(stats["val"]["files"])
    if not labelled or not val:
        raise ValueError("训练和校准均需有效裁决点，先导数据请使用先导验证模式")
    audit = json.loads((shared / "audit_rows.json").read_text("utf8"))
    rows = audit[:stats["train"]["points"]]
    class_map = weights(
        rows,
        meta["slots"],
        max_eff_ratio=args.max_slot_weight_ratio,
        max_upweight=args.max_slot_upweight,
    )
    classes = torch.tensor([class_map[r["gold"]] for r in rows], device=DEVICE)
    quality = torch.tensor([row_quality_weight(r) for r in rows], device=DEVICE)
    slot_kl_weights = torch.tensor(
        [max(0.35, min(2.5, class_map.get(k, 1.0))) for k in meta["slots"]],
        dtype=torch.float32,
        device=DEVICE,
    )

    active_slots = set(meta.get("active_slots") or [])
    if active_slots:
        active_mask = torch.tensor([k in active_slots for k in meta["slots"]], dtype=torch.bool, device=DEVICE)
    else:
        active_mask = None

    if teacher:
        model = Teacher(meta["backbone"], use_structure=args.teacher_structure, dropout=args.dropout, sense_head=args.sense_head)
        meta["teacher_structure"] = bool(args.teacher_structure)
        write(out / "corpus.json", meta)
        write(out / "weights.json", dict(
            classes=class_map,
            source={"reviewed_book": 1.0, "synthetic": 1.0, "llm_synth": 1.0},
            max_slot_weight_ratio=float(args.max_slot_weight_ratio),
            max_slot_upweight=float(args.max_slot_upweight),
        ))
    else:
        student_dropout = 0.05 if args.dropout is None else args.dropout
        model = Student(
            meta["size"],
            meta["modern"],
            eager=False,
            dropout=student_dropout,
            sense_head=args.sense_head,
            sep_id=meta.get("sep_id"),
            max_seq_len=meta.get("max_seq_len", 128),
        )
        model.projections = torch.nn.ModuleList([torch.nn.Linear(teacher_dim, 256) for _ in range(3)])
        if meta["modern"]:
            model.encoder.load_state_dict(load(out / "modern.pt"))
        elif not pre and pool and not compact and (out / "pretrain_best.pt").exists():
            model.load_state_dict(load(out / "pretrain_best.pt")["pretrain"], strict=False)
    model.heads.attachment.requires_grad_(False)
    model.to(DEVICE)

    is_route_a = (not teacher) and (not pre) and bool(meta["modern"])
    warmup_epochs = min(max(0, args.warmup_epochs), max(0, args.epochs - 1)) if is_route_a else 0
    polish_epochs = max(0, args.polish_epochs) if (not teacher and not pre) else 0
    total_epochs = args.epochs + polish_epochs

    def build_optimizer(stage):
        if teacher:
            backbone_lower = meta["backbone"].lower()
            default_lr = 2e-5 if ("large" in backbone_lower and "modernbert" not in backbone_lower) else 3e-5
            lr = args.lr or default_lr
            head_lr = args.head_lr or 3e-4
            llrd = 0.92 if args.llrd is None else args.llrd
            return optimizer(model, lr, head_lr, llrd=llrd)
        if is_route_a and stage == "warmup":
            model.encoder.base.requires_grad_(False)
            head_lr = args.head_lr or 5e-4
            return optimizer(model, head_lr, head_lr, llrd=1.0)
        if stage == "polish":
            if is_route_a:
                model.encoder.base.requires_grad_(True)
            lr = args.polish_lr
            head_lr = args.polish_lr * 3.0
            llrd = 0.95 if is_route_a else 1.0
            return optimizer(model, lr, head_lr, llrd=llrd)
        if is_route_a:
            model.encoder.base.requires_grad_(True)
            lr = args.lr or 8e-5
            head_lr = args.head_lr or 3e-4
            llrd = 0.92 if args.llrd is None else args.llrd
            return optimizer(model, lr, head_lr, llrd=llrd)
        lr = args.lr or 2e-4
        head_lr = args.head_lr or 5e-4
        llrd = 1.0 if args.llrd is None else args.llrd
        return optimizer(model, lr, head_lr, llrd=llrd)

    stage = "warmup" if warmup_epochs > 0 else "main"
    opt = build_optimizer(stage)
    ema = ModelEMA(model, decay=args.ema_decay) if (not teacher and not pre and args.ema_decay > 0) else None
    last = out / f"{name}_last.pt"
    start, best = 0, -float("inf")
    if args.resume:
        saved = load(last)
        start, best = saved["epoch"], saved["best"]
        if start >= args.epochs and polish_epochs > 0:
            stage = "polish"
            opt = build_optimizer(stage)
        elif is_route_a and start >= warmup_epochs:
            stage = "main"
            opt = build_optimizer(stage)
        model.load_state_dict(saved["model"])
        opt.load_state_dict(saved["optimizer"])
    if args.compile and DEVICE == "cuda" and not teacher:
        model.encoder.compile(dynamic=True)

    def init_rates(optim):
        rs = [g.get("initial_lr", g["lr"]) for g in optim.param_groups]
        for group, rate in zip(optim.param_groups, rs):
            group["initial_lr"] = rate
        return rs

    rates = init_rates(opt)
    args_snapshot = {k: str(v) if isinstance(v, Path) else v for k, v in vars(args).items()}
    print(
        name, DEVICE, "BF16", BF16,
        "参数", sum(p.numel() for p in model.parameters()),
        "active_slots", int(active_mask.sum()) if active_mask is not None else "all",
        args_snapshot,
        flush=True,
    )
    trace = out / f"{name}_trace.jsonl"
    no_improve = 0
    with trace.open("a" if args.resume else "w", encoding="utf8") as log:
        def record(event):
            print(
                name,
                " ".join(f"{k}={v:.5g}" if isinstance(v, float) else f"{k}={v}" for k, v in event.items()),
                flush=True,
            )
            print(json.dumps(event), file=log, flush=True)

        for epoch in range(start, total_epochs):
            if is_route_a and stage == "warmup" and epoch >= warmup_epochs:
                stage = "main"
                opt = build_optimizer(stage)
                rates = init_rates(opt)
                if ema is not None:
                    ema = ModelEMA(model, decay=args.ema_decay)
                print(f"路线 A 切换至阶段 2（解冻主干 LLRD，epoch={epoch + 1}）", flush=True)
            elif stage != "polish" and polish_epochs > 0 and epoch >= args.epochs:
                stage = "polish"
                # 阶段三从当前最优权重起步做低 LR 校准精修
                best_ckpt = out / f"{name}_best.pt"
                if best_ckpt.exists():
                    best_state = load(best_ckpt)[name]
                    model.load_state_dict(best_state, strict=False)
                opt = build_optimizer(stage)
                rates = init_rates(opt)
                if ema is not None:
                    ema = ModelEMA(model, decay=args.ema_decay)
                print(f"进入阶段 3（低 LR 长尾校准精修，epoch={epoch + 1}）", flush=True)

            random.seed(42 + epoch)
            torch.manual_seed(42 + epoch)
            pool.sort()
            random.shuffle(pool)
            model.train()
            begin = perf_counter()
            sums = {}
            steps = seen = points = 0
            epoch_files = [None] if (stage == "polish" or not pool) else pool
            for j, f in enumerate(epoch_files):
                data = read([f], True) if f else labelled
                repeats = None
                if f and args.pool_balance and not pre:
                    repeats = compute_pool_repeats(data, active_mask, meta.get("slot_train_counts", {}), meta["slots"])
                loader = batches(
                    data,
                    args,
                    teacher,
                    labelled if f and not pre else None,
                    pre=pre,
                    pad_id=pad_id,
                    pool_repeats=repeats,
                )
                for i, batch in enumerate(loader):
                    if stage == "warmup":
                        stage_epoch = epoch
                        stage_total = max(1, warmup_epochs)
                        warmup_frac = 0.15
                    elif stage == "polish":
                        stage_epoch = epoch - args.epochs
                        stage_total = max(1, polish_epochs)
                        warmup_frac = 0.10
                    elif is_route_a and warmup_epochs > 0:
                        stage_epoch = epoch - warmup_epochs
                        stage_total = max(1, args.epochs - warmup_epochs)
                        warmup_frac = 0.08
                    else:
                        stage_epoch = epoch
                        stage_total = max(1, args.epochs)
                        warmup_frac = 0.10 if teacher else 0.09
                    progress = (stage_epoch + (j + (i + 1) / len(loader)) / max(1, len(epoch_files))) / stage_total
                    scale = lr_schedule(progress, warmup_frac=warmup_frac, min_ratio=0.10)
                    for g, lr in zip(opt.param_groups, rates):
                        g["lr"] = lr * scale
                    b = move(batch)
                    opt.zero_grad(set_to_none=True)
                    with torch.autocast(DEVICE, dtype=torch.bfloat16, enabled=BF16):
                        parts = objective(
                            model,
                            b,
                            args,
                            name,
                            quality,
                            classes,
                            compact,
                            active_mask=active_mask,
                            student_anchors=same_family_modern,
                            kl_scale_override=args.polish_kl if stage == "polish" else None,
                            slot_kl_weights=slot_kl_weights,
                        )
                        loss = sum(parts.values())
                    loss.backward()
                    norm = torch.nn.utils.clip_grad_norm_(model.parameters(), 1.0)
                    opt.step()
                    if ema is not None and stage != "warmup":
                        ema.update(model)
                    steps += 1
                    seen += len(b["x"])
                    points += len(b["p"])
                    for k, v in dict(parts, loss=loss, grad_norm=norm).items():
                        sums[k] = sums.get(k, 0.0) + v.detach()
                    if steps == 1 or steps % args.log_every == 0:
                        record(dict(
                            epoch=epoch + 1,
                            stage=stage,
                            step=steps,
                            progress=progress,
                            lr=max(rates) * scale,
                            loss=float(loss.detach()),
                            grad_norm=float(norm.detach()),
                            sentences=seen,
                            points=points,
                            sentences_s=seen / (perf_counter() - begin),
                        ))
            metrics = {k: float(v) / steps for k, v in sums.items()}
            used_ema = False
            ema_backup = None
            if not pre:
                raw_metrics = validate(model, val, args, teacher, pad_id=pad_id, audit=audit, fit_temp=teacher)
                raw_score = select_score(raw_metrics, pre, args.select)
                metrics.update(raw_metrics)
                score = raw_score
                if ema is not None and stage != "warmup" and ema.updates > 0:
                    ema_backup = ema.apply_to(model)
                    ema_metrics = validate(model, val, args, teacher, pad_id=pad_id, audit=audit, fit_temp=False)
                    ema_score = select_score(ema_metrics, pre, args.select)
                    metrics["ema_select_score"] = ema_score
                    metrics["ema_accuracy"] = ema_metrics["accuracy"]
                    metrics["ema_macro_f1_stable"] = ema_metrics["macro_f1_stable"]
                    if ema_score >= raw_score:
                        used_ema = True
                        metrics.update(ema_metrics)
                        score = ema_score
                    else:
                        ema.restore(model, ema_backup)
                        ema_backup = None
            else:
                score = select_score(metrics, pre, args.select)

            improved = score > best
            event = dict(
                epoch=epoch + 1,
                stage=stage,
                used_ema=used_ema,
                steps=steps,
                seconds=perf_counter() - begin,
                points=points,
                sentences=seen,
                select_score=score,
                best=improved,
                **metrics,
            )
            record(event)
            if improved:
                best = score
                no_improve = 0
                state = {name: copy.deepcopy(model.state_dict())}
                if name == "student":
                    state.update(
                        meta,
                        tokenizer=(out / "tokenizer.json").read_text("utf8"),
                        sense_head=args.sense_head,
                        train_args=args_snapshot,
                    )
                    state[name] = strip_training_only_weights(state[name])
                else:
                    state["sense_head"] = args.sense_head
                    state["train_args"] = args_snapshot
                torch.save(state, out / f"{name}_best.pt")
                write(out / f"{name}_eval.json", event)
            else:
                no_improve += 1
            if ema_backup is not None:
                ema.restore(model, ema_backup)
            if args.save_resume and (epoch + 1) % args.save_resume == 0:
                torch.save(dict(model=model.state_dict(), optimizer=opt.state_dict(), epoch=epoch + 1, best=best), last)
            if args.patience > 0 and stage == "main" and no_improve >= args.patience:
                print(f"{name} 触发早停（连续 {no_improve} 轮未提升）", flush=True)
                break


if __name__ == "__main__":
    train("teacher")
