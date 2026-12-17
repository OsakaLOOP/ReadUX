"""System 1 的学生编码器、师生共用分类头和词素级蒸馏目标。"""
import torch
from torch import nn
import torch.nn.functional as F


class RMSNorm(nn.Module):
    def __init__(self):
        super().__init__()
        self.weight = nn.Parameter(torch.ones(256))

    def forward(self, x):
        return x * torch.rsqrt(x.square().mean(-1, keepdim=True) + 1e-6) * self.weight


class Block(nn.Module):
    def __init__(self):
        super().__init__()
        self.pre = RMSNorm()
        self.qkv = nn.Linear(256, 768, bias=False)
        self.output = nn.Linear(256, 256, bias=False)
        self.post = RMSNorm()
        self.up_gate = nn.Linear(256, 1280, bias=False)
        self.down = nn.Linear(640, 256, bias=False)

    def forward(self, x, cos, sin, attn_mask=None):
        def rotate(t):
            a, b = t.chunk(2, dim=-1)
            return torch.cat((a * cos - b * sin, a * sin + b * cos), dim=-1)

        batch, length = x.shape[:2]
        q, k, v = self.qkv(self.pre(x)).reshape(batch, length, 3, 4, 64).permute(2, 0, 3, 1, 4).unbind(0)
        scores = rotate(q) @ rotate(k).transpose(-1, -2) / 8.0
        if attn_mask is not None:
            scores = scores.masked_fill(~attn_mask[:, None, None, :], float("-inf"))
        h = scores.softmax(-1) @ v
        x = x + self.output(h.transpose(1, 2).reshape(batch, length, 256))
        up, gate = self.up_gate(self.post(x)).chunk(2, -1)
        return x + self.down(up * F.silu(gate))


class Encoder(nn.Module):
    def __init__(self):
        super().__init__()
        self.word = nn.Embedding(24000, 128)
        self.project = nn.Linear(128, 256, bias=False)
        self.pos = nn.Embedding(16, 32)
        self.dep = nn.Embedding(24, 32)
        self.depth = nn.Embedding(5, 8)
        self.structure = nn.Linear(72, 256, bias=False)
        self.layers = nn.ModuleList(Block() for _ in range(8))
        self.norm = RMSNorm()
        angles = torch.outer(torch.arange(128), 10000 ** (-torch.arange(32) / 32))
        self.register_buffer("cos", angles.cos())
        self.register_buffer("sin", angles.sin())

    def forward(self, tokens, attn_mask=None):
        word, pos, dep, depth = tokens.unbind(-1)
        features = torch.cat((self.pos(pos), self.dep(dep), self.depth(depth)), dim=-1)
        x = self.project(self.word(word)) + self.structure(features)
        length = x.shape[1]
        for layer in self.layers:
            x = layer(x, self.cos[:length], self.sin[:length], attn_mask)
        return self.norm(x)


class Attachment(nn.Module):
    def __init__(self, width):
        super().__init__()
        self.dep = nn.Linear(width, 64)
        self.head = nn.Linear(width, 64)
        self.bilinear = nn.Linear(64, 64, bias=False)
        self.affine = nn.Linear(128, 1)

    def forward(self, pairs):
        d, h = pairs.chunk(2, dim=-1)
        d, h = self.dep(d), self.head(h)
        return (self.bilinear(d) * h).sum(-1, keepdim=True) + self.affine(torch.cat((d, h), -1))


class Heads(nn.Module):
    def __init__(self, width=256):
        super().__init__()
        self.sense = nn.Sequential(nn.Linear(width * 4, 256), nn.SiLU(), nn.Linear(256, 256))
        self.attachment = Attachment(width)


class Student(nn.Module):
    def __init__(self):
        super().__init__()
        self.encoder = Encoder()
        self.heads = Heads()


def pool_morphemes(hidden, spans):
    """按各自分词器的区间池化，返回同一组 UniDic 词素。"""
    return torch.stack([hidden[a:b].mean(0) for a, b in spans])


def classify(heads, hidden, cls, start, point, slots):
    def pool(span):
        a, b = span
        return hidden[a - start:b - start].mean(0)

    spans = [point["dep_morpheme_range"]]
    if point["head_morpheme_range"]:
        spans.append(point["head_morpheme_range"])
    spans.extend((i, i + 1) for i in (h["head_morpheme_idx"] for h in point["candidate_heads"]))
    if any(not start <= a < b <= start + len(hidden) for a, b in spans):
        return None
    d = pool(point["dep_morpheme_range"])
    if point["kind"] == "repair_attachment":
        h = torch.stack([hidden[v["head_morpheme_idx"] - start] for v in point["candidate_heads"]])
        return heads.attachment(torch.cat((d.expand_as(h), h), -1)).flatten()
    h = pool(point["head_morpheme_range"]) if point["head_morpheme_range"] else cls
    legal = [slots[v["global_slot_key"]] for v in point["options"]]
    return heads.sense(torch.cat((d, h, d * h, cls)))[legal]


def distill(student, teacher, student_words, teacher_words, projection, label=None,
            class_weight=1.0, attachment=False):
    """双方 logits 采用相同的合法候选顺序，未标注样本仅参与软目标和表征对齐。"""
    kl = F.kl_div(F.log_softmax(student / 3, -1), F.softmax(teacher.detach() / 3, -1),
                  reduction="sum")
    align = 1 - F.cosine_similarity(student_words, projection(teacher_words.detach()), dim=-1).mean()
    loss = 0.7 * 9 * kl + 0.1 * align
    if label is not None:
        ce = -F.log_softmax(student, -1)[label]
        loss += 0.3 * (ce if attachment else class_weight * (1 - (-ce).exp()).square() * ce)
    return loss
