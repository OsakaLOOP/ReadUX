"""教师、表征预训练和任务蒸馏共用训练调度与轨迹记录。"""
import argparse
from collections import Counter
import json
import math
from pathlib import Path
import random
import re
from time import perf_counter

import numpy as np
import torch
import torch.nn.functional as F
from sklearn.metrics import f1_score
from dataset import write
from infer_teacher_soft import Teacher, DEVICE, BF16, batches, move, forward, words
from model import Student

LAYER_RE = re.compile(r"(?:^|\.)(?:layers|layer)\.(\d+)\.")


def arguments(name):
    teacher = name == "teacher"
    p = argparse.ArgumentParser()
    p.add_argument("data", type=Path)
    p.add_argument("out", type=Path)
    p.add_argument("--batch", type=int, default=32 if teacher else 192)
    p.add_argument("--tokens", type=int, default=4096 if teacher else 16384)
    p.add_argument("--workers", type=int, default=0)
    p.add_argument("--epochs", type=int, default={"teacher": 12, "student": 18, "pretrain": 3, "cache": 1}[name])
    p.add_argument("--lr", type=float)
    p.add_argument("--head-lr", type=float)
    p.add_argument("--llrd", type=float, default=None, help="分层学习率衰减系数（教师默认 0.92，路线 A 默认 0.90）")
    p.add_argument("--warmup-epochs", type=int, default=2, help="路线 A 阶段一冻结主干预热轮数")
    p.add_argument("--patience", type=int, default=3 if teacher else 0, help="验证集早停容忍轮数（0 关闭）")
    p.add_argument("--teacher-structure", action="store_true", help="给教师启用 upos/deprel/quote_depth 残差")
    p.add_argument("--dropout", type=float, default=None, help="覆盖编码器 dropout")
    p.add_argument("--select", choices=["val_loss", "composite", "macro_f1_supported"], default="composite")
    p.add_argument("--focal-gamma", type=float, default=0.0)
    p.add_argument("--label-smoothing", type=float, default=0.05 if teacher else 0.0)
    p.add_argument("--temperature", type=float, default=2.0)
    p.add_argument("--kl", type=float, default=1.0)
    p.add_argument("--align", type=float, default=0.2)
    p.add_argument("--supervision", type=float, default=0.8)
    p.add_argument("--compile", action="store_true")
    p.add_argument("--resume", action="store_true")
    p.add_argument("--save-resume", type=int, default=0)
    p.add_argument("--log-every", type=int, default=10)
    p.add_argument("--align-mode", choices=["full_words", "point_span"], default="full_words")
    args = p.parse_args()
    torch.manual_seed(42)
    meta = json.loads((args.out / "corpus.json").read_text("utf8"))
    return args, meta


def load(path):
    return torch.load(path, map_location="cpu", mmap=True, weights_only=True)


def is_head_or_structure_param(name):
    if name.startswith(("heads.", "projection.", "pos.", "dep.", "depth.", "structure.")):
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


def weights(rows, keys):
    counts = Counter(r["gold"] for r in rows)
    manual = Counter(r["category"] for r in rows if r.get("origin") == "manual")
    synthetic_slot = Counter(r["gold"] for r in rows if r.get("text_source") == "synthetic")
    total = Counter(r["category"] for r in rows)
    peaks = {k: max(n for s, n in counts.items() if s.split("::")[0] == k) for k in total}
    result = {}
    for key, n in counts.items():
        k = key.split("::")[0]
        # 定向补样占比高或已由合成例句补齐的稀有槽位不再叠加逆频权重，防止对合成句式过拟合。
        if manual[k] > 0.2 * total[k] or synthetic_slot[key] > 0.2 * n:
            result[key] = 1.0
        else:
            result[key] = min(1.5, (peaks[k] / n) ** 0.25)
    return result


def row_quality_weight(r):
    if r.get("provenance") == "llm_synth":
        return 0.6
    if r.get("text_source") == "synthetic":
        return 0.75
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


@torch.no_grad()
def validate(model, data, args, teacher, pad_id=0, audit=None):
    model.eval()
    results = []
    audit_ids = []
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
    gold, pred, loss = torch.cat(results).cpu().numpy().T
    metrics = compute_split_metrics(gold, pred, loss)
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


def alignment(model, w, b, compact):
    target = b["target"].float()
    if not compact and target.ndim == 3 and w.ndim == 2:
        target = target[:, -1]
    loss = 1.0 - F.cosine_similarity(w, model.projection(target).float(), dim=-1)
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


def objective(model, b, args, name, quality, classes, compact, active_mask=None, student_anchors=False):
    if name == "pretrain":
        states = model.encoder(b["x"], b["mask"], anchors=True)
        target = b["target"].float()
        pairs = zip(states, target.unbind(1)) if target.ndim == 3 else [(states[-1], target)]
        losses = []
        for h, t in pairs:
            a, z = words(h, b), model.projection(t).float()
            loss = 1.0 - F.cosine_similarity(a, z) + F.smooth_l1_loss(a, z, reduction="none").mean(1)
            losses.append((loss / b["lengths"][b["wi"]]).sum() / len(b["lengths"]))
        return {"representation": torch.stack(losses).mean()}
    use_anchors = (name == "student") and student_anchors and (not compact) and ("target" in b) and (b["target"].ndim == 3)
    scores, w = forward(model, b, name == "teacher", anchors=use_anchors, compact=compact)
    p = b["p"]
    y = p[:, 5]
    if name == "teacher":
        if args.label_smoothing > 0.0:
            valid = p[:, 7:] >= 0
            log_p = scores.masked_fill(~valid, -1e4).log_softmax(dim=1)
            nll = -log_p.gather(1, y.clamp_min(0)[:, None]).squeeze(1)
            smooth = -(log_p * valid.float()).sum(dim=1) / valid.float().sum(dim=1).clamp_min(1)
            ce = (1.0 - args.label_smoothing) * nll + args.label_smoothing * smooth
            if (y < 0).any():
                ce = ce.masked_fill(y < 0, 0.0)
        else:
            ce = F.cross_entropy(scores, y, ignore_index=-1, reduction="none")
        return {"ce": (ce * (1.0 - (-ce).exp()).pow(args.focal_gamma) * classes[p[:, 6]] * quality[p[:, 6]]).mean()}
    ce = F.cross_entropy(scores, y, ignore_index=-1, reduction="none")
    t = args.temperature
    if active_mask is not None:
        legal = p[:, 7:]
        valid_pos = legal >= 0
        active_pos = valid_pos & active_mask[legal.clamp_min(0)]
        # 至少包含 2 个活跃候选槽位的裁决点才参与 KL 蒸馏；未训练的稀有候选槽位在 KL 分布内屏蔽，
        # 既彻底阻断未训练类别的随机教师头噪声，又避免单个稀缺义项误杀整个高频词条的蒸馏点。
        kl_mask = active_pos.sum(dim=1) >= 2
        if kl_mask.any():
            s_kl = scores.masked_fill(~active_pos, -1e4)
            t_kl = b["soft"].float().masked_fill(~active_pos, -1e4)
            kl_per_point = F.kl_div(
                (s_kl / t).log_softmax(1),
                (t_kl / t).softmax(1),
                reduction="none",
            ).sum(dim=1)
            kl = (kl_per_point * kl_mask.float()).sum() / kl_mask.float().sum()
        else:
            kl = scores.sum() * 0.0
    else:
        kl = F.kl_div(
            (scores / t).log_softmax(1),
            (b["soft"].float() / t).softmax(1),
            reduction="batchmean",
        )
    return dict(
        kl=args.kl * t * t * kl,
        align=args.align * alignment(model, w, b, compact),
        supervision=args.supervision * (ce * quality[p[:, 6].clamp_min(0)]).sum() / (y >= 0).sum().clamp_min(1),
    )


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

    # 复用分片索引，词素向量由操作系统按需映射。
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
    class_map = weights(rows, meta["slots"])
    classes = torch.tensor([class_map[r["gold"]] for r in rows], device=DEVICE)
    quality = torch.tensor([row_quality_weight(r) for r in rows], device=DEVICE)

    active_slots = set(meta.get("active_slots") or [])
    if active_slots:
        active_mask = torch.tensor([k in active_slots for k in meta["slots"]], dtype=torch.bool, device=DEVICE)
    else:
        active_mask = None

    if teacher:
        model = Teacher(meta["backbone"], use_structure=args.teacher_structure, dropout=args.dropout)
        meta["teacher_structure"] = bool(args.teacher_structure)
        write(out / "corpus.json", meta)
        write(out / "weights.json", dict(
            classes=class_map,
            source={"reviewed_book": 1.0, "synthetic": 0.75, "llm_synth": 0.6},
        ))
    else:
        student_dropout = 0.05 if args.dropout is None else args.dropout
        model = Student(meta["size"], meta["modern"], eager=False, dropout=student_dropout)
        model.projection = torch.nn.Linear(teacher_dim, 256)
        if meta["modern"]:
            model.encoder.load_state_dict(load(out / "modern.pt"))
        elif not pre and pool and not compact and (out / "pretrain_best.pt").exists():
            model.load_state_dict(load(out / "pretrain_best.pt")["pretrain"])
    model.heads.attachment.requires_grad_(False)
    model.to(DEVICE)

    is_route_a = (not teacher) and (not pre) and bool(meta["modern"])
    warmup_epochs = min(max(0, args.warmup_epochs), max(0, args.epochs - 1)) if is_route_a else 0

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
        if is_route_a:
            model.encoder.base.requires_grad_(True)
            lr = args.lr or 4e-5
            head_lr = args.head_lr or 2.5e-4
            llrd = 0.90 if args.llrd is None else args.llrd
            return optimizer(model, lr, head_lr, llrd=llrd)
        lr = args.lr or 2e-4
        head_lr = args.head_lr or 5e-4
        llrd = 1.0 if args.llrd is None else args.llrd
        return optimizer(model, lr, head_lr, llrd=llrd)

    stage = "warmup" if warmup_epochs > 0 else "main"
    opt = build_optimizer(stage)
    last = out / f"{name}_last.pt"
    start, best = 0, -float("inf")
    if args.resume:
        saved = load(last)
        start, best = saved["epoch"], saved["best"]
        if is_route_a and start >= warmup_epochs:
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
    print(
        name, DEVICE, "BF16", BF16,
        "参数", sum(p.numel() for p in model.parameters()),
        "active_slots", int(active_mask.sum()) if active_mask is not None else "all",
        vars(args),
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

        for epoch in range(start, args.epochs):
            if is_route_a and stage == "warmup" and epoch >= warmup_epochs:
                stage = "main"
                opt = build_optimizer(stage)
                rates = init_rates(opt)
                print(f"路线 A 切换至阶段 2（解冻主干 LLRD，epoch={epoch + 1}）", flush=True)

            random.seed(42 + epoch)
            torch.manual_seed(42 + epoch)
            pool.sort()
            random.shuffle(pool)
            model.train()
            begin = perf_counter()
            sums = {}
            steps = seen = points = 0
            for j, f in enumerate(pool or [None]):
                data = read([f], True) if f else labelled
                loader = batches(data, args, teacher, labelled if f and not pre else None, pre=pre, pad_id=pad_id)
                for i, batch in enumerate(loader):
                    if stage == "warmup":
                        stage_epoch = epoch
                        stage_total = max(1, warmup_epochs)
                        warmup_frac = 0.15
                    elif is_route_a and warmup_epochs > 0:
                        stage_epoch = epoch - warmup_epochs
                        stage_total = max(1, args.epochs - warmup_epochs)
                        warmup_frac = 0.08
                    else:
                        stage_epoch = epoch
                        stage_total = max(1, args.epochs)
                        warmup_frac = 0.10 if teacher else 0.09
                    progress = (stage_epoch + (j + (i + 1) / len(loader)) / max(1, len(pool))) / stage_total
                    scale = lr_schedule(progress, warmup_frac=warmup_frac, min_ratio=0.10)
                    for g, lr in zip(opt.param_groups, rates):
                        g["lr"] = lr * scale
                    b = move(batch)
                    opt.zero_grad(set_to_none=True)
                    with torch.autocast(DEVICE, dtype=torch.bfloat16, enabled=BF16):
                        parts = objective(
                            model, b, args, name, quality, classes, compact,
                            active_mask=active_mask,
                            student_anchors=same_family_modern,
                        )
                        loss = sum(parts.values())
                    loss.backward()
                    norm = torch.nn.utils.clip_grad_norm_(model.parameters(), 1.0)
                    opt.step()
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
            if not pre:
                metrics.update(validate(model, val, args, teacher, pad_id=pad_id, audit=audit))
            score = select_score(metrics, pre, args.select)
            improved = score > best
            event = dict(
                epoch=epoch + 1,
                stage=stage,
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
                state = {name: model.state_dict()}
                if name == "student":
                    state.update(meta, tokenizer=(out / "tokenizer.json").read_text("utf8"))
                    state[name] = {k: v for k, v in state[name].items() if not k.startswith("projection.")}
                torch.save(state, out / f"{name}_best.pt")
                write(out / f"{name}_eval.json", event)
            else:
                no_improve += 1
            if args.save_resume and (epoch + 1) % args.save_resume == 0:
                torch.save(dict(model=model.state_dict(), optimizer=opt.state_dict(), epoch=epoch + 1, best=best), last)
            if args.patience > 0 and stage != "warmup" and no_improve >= args.patience:
                print(f"{name} 触发早停（连续 {no_improve} 轮未提升）", flush=True)
                break


if __name__ == "__main__":
    train("teacher")
