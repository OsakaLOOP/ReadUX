"""按实际词频裁剪日语 ModernBERT 的 Unigram 词表、嵌入及架构感知层选择。"""
from collections import Counter
import json
import math
import torch
from torch import nn
from tokenizers import Tokenizer
from huggingface_hub import hf_hub_download
from transformers import AutoModel, ModernBertConfig, ModernBertModel


def select_modernbert_layers(orig_layers, layers=None, layer_indices=None, global_every=3):
    """选择保留的 ModernBERT 层索引，尽量保留首尾与周期性全局注意力层。"""
    if layer_indices:
        picked = sorted({int(i) for i in layer_indices if 0 <= int(i) < orig_layers})
        if not picked:
            raise ValueError("layer_indices 不含合法层索引")
        return picked
    if layers is None or int(layers) >= orig_layers:
        return list(range(orig_layers))
    k = max(1, min(int(layers), orig_layers))
    if orig_layers == 10 and global_every == 3:
        # 7 层 [0,1,2,3,5,7,9] 重编号为 0..6 后，0/3/6 恰好对应原全局注意力层 0/3/9。
        presets = {
            7: [0, 1, 2, 3, 5, 7, 9],
            8: [0, 1, 2, 3, 4, 6, 8, 9],
            9: [0, 1, 2, 3, 4, 5, 6, 8, 9],
        }
        if k in presets:
            return presets[k]
    if k == 1:
        return [orig_layers - 1]
    # 通用均匀采样并确保包含首层 0 与顶层 orig_layers-1
    picked = sorted({round(i * (orig_layers - 1) / (k - 1)) for i in range(k)})
    while len(picked) < k:
        for idx in range(orig_layers):
            if idx not in picked:
                picked.append(idx)
                if len(picked) == k:
                    break
        picked.sort()
    return picked


class ModernEncoder(nn.Module):
    def __init__(self, config, attn_implementation="sdpa", dropout=0.05, sep_id=None):
        super().__init__()
        cfg_dict = dict(config)
        # 移除仅用于记录的非标准配置字段，避免 ModernBertConfig 告警
        cfg_dict.pop("selected_layer_indices", None)
        cfg_sep = cfg_dict.pop("student_sep_id", None)
        self.sep_id = sep_id if sep_id is not None else cfg_sep
        cfg = ModernBertConfig.from_dict(cfg_dict)
        cfg._attn_implementation = attn_implementation
        cfg.reference_compile = False
        if dropout is not None:
            cfg.attention_dropout = float(dropout)
            cfg.mlp_dropout = float(dropout)
        self.base = ModernBertModel(cfg)
        self.pos = nn.Embedding(16, 32)
        self.dep = nn.Embedding(24, 32)
        self.depth = nn.Embedding(5, 8)
        self.structure = nn.Linear(72, cfg.hidden_size, bias=False)
        nn.init.zeros_(self.structure.weight)
        self.segment = nn.Embedding(3, cfg.hidden_size)
        nn.init.zeros_(self.segment.weight)

    def forward(self, tokens, attn_mask=None, anchors=False):
        word, pos, dep, depth = tokens.unbind(-1)
        x = self.base.get_input_embeddings()(word)
        x = x + self.structure(torch.cat([self.pos(pos), self.dep(dep), self.depth(depth)], -1))
        if self.sep_id is not None:
            seg = torch.cumsum((word == self.sep_id).to(torch.long), dim=-1).clamp(max=2)
            x = x + self.segment(seg)
        mask = attn_mask.long() if attn_mask is not None else None
        out = self.base(inputs_embeds=x, attention_mask=mask, output_hidden_states=anchors)
        if not anchors:
            return out.last_hidden_state
        n_layers = len(self.base.layers)
        a1 = max(1, n_layers // 3)
        a2 = max(a1 + 1, (2 * n_layers) // 3)
        a2 = min(a2, n_layers)
        return [out.hidden_states[a1], out.hidden_states[a2], out.last_hidden_state]


def prune(surfaces, size, meta, out, layers=None, layer_indices=None):
    name = "sbintuitions/modernbert-ja-30m"
    # 直接使用发布的 Unigram 词表，保留原始编号和分词规则。
    tok = Tokenizer.from_file(hf_hub_download(name, "tokenizer.json"))
    spec = json.loads(tok.to_str())
    model = spec["model"]
    vocab = model["vocab"]
    cls_id, pad_id = tok.token_to_id("<cls>"), tok.token_to_id("<pad>")
    sep_id = tok.token_to_id("<sep>")
    if sep_id is None:
        sep_id = tok.token_to_id("</s>")
    keep = {cls_id, pad_id, model["unk_id"]}
    if sep_id is not None:
        keep.add(sep_id)
    keep.update(t["id"] for t in spec["added_tokens"] if t["special"])
    keep.update(i for i, (piece, _) in enumerate(vocab) if piece.startswith("<0x"))
    # 强制保留词表中的全部单字符平假名/片假名基础单元，避免罕见假名拼写退化为字节回退
    for i, (piece, _) in enumerate(vocab):
        bare = piece[1:] if piece.startswith("▁") else piece
        if len(bare) == 1 and (("\u3041" <= bare <= "\u3096") or ("\u30a1" <= bare <= "\u30f6") or bare == "ー"):
            keep.add(i)
    counts = Counter()
    for word, n in Counter(surfaces).items():
        for i in tok.encode(word, add_special_tokens=False).ids:
            counts[i] += n
    # 结合语料词频与原 Unigram 先验得分平滑排序，防止低频但通用度高的假名/词元被任意编号截断
    ranked = sorted(
        range(len(vocab)),
        key=lambda i: -(math.log1p(counts[i]) + 0.15 * float(vocab[i][1])),
    )
    for i in ranked:
        if len(keep) >= size:
            break
        keep.add(i)
    order = sorted(keep)
    remap = {v: i for i, v in enumerate(order)}
    model["vocab"] = [vocab[i] for i in order]
    model["unk_id"] = remap[model["unk_id"]]
    spec.update(added_tokens=[], post_processor=None, padding=None, truncation=None)
    tokenizer = Tokenizer.from_str(json.dumps(spec))
    base = AutoModel.from_pretrained(name, attn_implementation="eager")
    config = base.config.to_dict()
    orig_layers = int(config.get("num_hidden_layers", 10))
    global_every = int(config.get("global_attn_every_n_layers", 3))
    picked = select_modernbert_layers(orig_layers, layers=layers, layer_indices=layer_indices, global_every=global_every)
    layer_remap = {old_idx: new_idx for new_idx, old_idx in enumerate(picked)}
    config.update(
        vocab_size=len(order),
        pad_token_id=remap[pad_id],
        num_hidden_layers=len(picked),
        selected_layer_indices=picked,
    )
    if sep_id is not None:
        config["student_sep_id"] = remap[sep_id]
        meta["sep_id"] = remap[sep_id]
    meta.update(cls_id=remap[cls_id], student_pad_id=remap[pad_id], modern=config)
    enc = ModernEncoder(config, attn_implementation="eager", dropout=0.0)
    params = {}
    for k, v in base.state_dict().items():
        if k.startswith("layers."):
            parts = k.split(".", 2)
            old_idx = int(parts[1])
            if old_idx not in layer_remap:
                continue
            k = f"layers.{layer_remap[old_idx]}.{parts[2]}"
        params[k] = v
    params["embeddings.tok_embeddings.weight"] = base.get_input_embeddings().weight.detach()[order]
    enc.base.load_state_dict(params)
    torch.save(enc.state_dict(), out / "modern.pt")
    print(f"ModernBERT 裁剪完成: vocab={len(order)} layers={len(picked)} ({picked})", flush=True)
    return tokenizer
