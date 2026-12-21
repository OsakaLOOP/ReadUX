"""按子词预算组批，共享句内全部裁决点的词素向量。"""
import random
from functools import partial
import torch
from torch import nn
from torch.nn.utils.rnn import pad_sequence
from torch.utils.data import DataLoader
from model import Heads

DEVICE = "cuda" if torch.cuda.is_available() else "cpu"
BF16 = DEVICE == "cuda" and torch.cuda.is_bf16_supported()
if DEVICE == "cuda":
    torch.set_float32_matmul_precision("high")


class Teacher(nn.Module):
    def __init__(self, name, use_structure=False, dropout=None, sense_head="mlp"):
        super().__init__()
        from transformers import AutoConfig, AutoModel
        cfg = AutoConfig.from_pretrained(name)
        model_type = getattr(cfg, "model_type", "")
        if dropout is None and model_type == "modernbert":
            dropout = 0.1
        if dropout is not None:
            for field in (
                "attention_dropout",
                "mlp_dropout",
                "hidden_dropout_prob",
                "attention_probs_dropout_prob",
            ):
                if hasattr(cfg, field):
                    setattr(cfg, field, float(dropout))
        if hasattr(cfg, "reference_compile"):
            cfg.reference_compile = False
        self.encoder = AutoModel.from_pretrained(name, config=cfg)
        self.use_structure = bool(use_structure)
        if self.use_structure:
            self.pos = nn.Embedding(16, 32)
            self.dep = nn.Embedding(24, 32)
            self.depth = nn.Embedding(5, 8)
            self.structure = nn.Linear(72, cfg.hidden_size, bias=False)
            nn.init.zeros_(self.structure.weight)
        self.heads = Heads(cfg.hidden_size, sense_head=sense_head)


def collate(rows, teacher, pad_id=0):
    offset = 2 if teacher else 0
    tokens = [r[offset] for r in rows]
    spans = [r[offset + 1] for r in rows]
    points = [r[4] for r in rows]
    x = pad_sequence(tokens, batch_first=True, padding_value=pad_id if teacher else 0)
    mask = torch.arange(x.size(1)) < torch.tensor(list(map(len, tokens)))[:, None]
    if not teacher and pad_id != 0:
        x[:, :, 0] = x[:, :, 0].masked_fill(~mask, pad_id)
    batch = torch.arange(len(rows))
    lengths = torch.tensor(list(map(len, spans)))
    wi = batch.repeat_interleave(lengths)
    pi = batch.repeat_interleave(torch.tensor(list(map(len, points))))
    p = torch.cat(points).long()
    p[:, :4] += (lengths.cumsum(0) - lengths)[pi, None]
    result = dict(
        x=x,
        mask=mask,
        spans=torch.cat(spans).long(),
        wi=wi,
        pi=pi,
        p=p,
        lengths=lengths,
    )
    if teacher and rows[0][0] is not None and rows[0][1] is not None:
        m_structs = []
        for r, sp in zip(rows, spans):
            s_tok, s_span = r[0], r[1]
            n_m = min(len(sp), len(s_span))
            idx = s_span[:n_m, 0].long()
            ms = s_tok[idx, 1:4].long()
            if n_m < len(sp):
                pad_m = torch.zeros(len(sp) - n_m, 3, dtype=torch.long)
                ms = torch.cat([ms, pad_m], dim=0)
            m_structs.append(ms)
        result["m_struct"] = torch.cat(m_structs, dim=0)
    if not teacher and len(rows[0]) > 5:
        result["soft"] = torch.cat([r[5] for r in rows])
        result["target"] = torch.cat([r[6] for r in rows])
    return result


def batches(data, args, teacher=False, labelled=None, shuffle=True, pre=False, pad_id=0, pool_repeats=None):
    if not pre and not teacher and len(data[0]) > 5 and data[0][6].ndim == 3 and labelled and labelled[0][6].ndim == 2:
        data = [(*r[:6], r[6][:, -1]) for r in data]
    size = args.batch
    budget = args.tokens
    offset = 2 if teacher else 0
    if pool_repeats is not None:
        base_indices = [i for i, rep in enumerate(pool_repeats) for _ in range(rep)]
    else:
        base_indices = list(range(len(data)))
    indices = sorted(
        base_indices,
        key=lambda i: len(data[i][offset]) + (random.uniform(-4, 4) if shuffle else 0),
    )

    def labelled_reserve(n):
        if not labelled:
            return 0
        return min(max(12, round(n / 4)), max(1, size // 2), len(labelled))

    batch_list = []
    i = 0
    while i < len(indices):
        start = i
        longest = 0
        while i < len(indices):
            longest = max(longest, len(data[indices[i]][offset]))
            n = i - start + 1
            reserve = labelled_reserve(n)
            if i > start and (n + reserve > size or (n + reserve) * (128 if labelled else longest) > budget):
                break
            i += 1
        batch_list.append(indices[start:i])
    if shuffle:
        random.shuffle(batch_list)
    if labelled:
        pool = []
        for batch in batch_list:
            for _ in range(labelled_reserve(len(batch))):
                if not pool:
                    pool = random.sample(range(len(labelled)), len(labelled))
                batch.append(len(data) + pool.pop())
        data = data + labelled
    return DataLoader(
        data,
        batch_sampler=batch_list,
        collate_fn=partial(collate, teacher=teacher, pad_id=pad_id),
        num_workers=args.workers,
        pin_memory=DEVICE == "cuda",
    )


def move(batch):
    return {k: v.to(DEVICE, non_blocking=True) for k, v in batch.items()}


def words(hidden, b):
    sums = nn.functional.pad(hidden.float().cumsum(1), (0, 0, 1, 0))
    a, z = b["spans"].T
    return (sums[b["wi"], z] - sums[b["wi"], a]) / (z - a)[:, None]


def features(w, cls, b):
    sums = nn.functional.pad(w.cumsum(0), (0, 0, 1, 0))
    a, z, c, d, has = b["p"][:, :5].T
    dep = (sums[z] - sums[a]) / (z - a)[:, None]
    head = (sums[d] - sums[c]) / (d - c)[:, None]
    return dep, torch.where(has[:, None].bool(), head, cls), cls


def teacher_anchor_indices(model, num_states):
    n_layers = getattr(model.encoder.config, "num_hidden_layers", num_states - 1)
    a1 = max(1, round(n_layers / 3))
    a2 = max(a1 + 1, round(2 * n_layers / 3))
    a2 = min(a2, num_states - 1)
    return a1, a2


def forward(model, b, teacher=False, anchors=False, compact=False, head_dropout=0.0):
    h_list = None
    if teacher:
        result = model.encoder(
            input_ids=b["x"],
            attention_mask=b["mask"].long(),
            output_hidden_states=anchors,
        )
        h = result.last_hidden_state
    else:
        if anchors and not compact:
            h_list = model.encoder(b["x"], b["mask"], anchors=True)
            h = h_list[-1]
        else:
            h = model.encoder(b["x"], b["mask"])
    w = words(h, b)
    if teacher and getattr(model, "use_structure", False) and "m_struct" in b:
        upos, deprel, depth = b["m_struct"].unbind(-1)
        struct = torch.cat((model.pos(upos), model.dep(deprel), model.depth(depth)), dim=-1)
        w = w + model.structure(struct).float()
    d, t, cls = features(w, h[:, 0].float()[b["pi"]], b)
    if (not teacher) and model.training and head_dropout > 0.0:
        drop_mask = torch.rand(t.size(0), 1, device=t.device) < float(head_dropout)
        t = torch.where(drop_mask, cls, t)
    logits = model.heads.sense(torch.cat((d, t, d * t, cls), -1)).float()
    legal = b["p"][:, 7:]
    scores = logits.gather(1, legal.clamp_min(0)).masked_fill(legal < 0, -1e4)
    if compact:
        w = torch.stack((d, t, cls), 1)
    elif anchors:
        if teacher:
            a1, a2 = teacher_anchor_indices(model, len(result.hidden_states))
            w = torch.stack([words(result.hidden_states[a1], b), words(result.hidden_states[a2], b), w], 1)
        elif h_list is not None:
            w = torch.stack([words(s, b) for s in h_list], 1)
    return scores, w
