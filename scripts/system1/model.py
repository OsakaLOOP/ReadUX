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
        q, k = rotate(q).to(v.dtype), rotate(k).to(v.dtype)
        if torch.onnx.is_in_onnx_export():
            h = (q @ k.transpose(-1, -2) / 8.).softmax(-1) @ v
        else:
            mask = None if attn_mask is None else attn_mask[:, None, None, :]
            h = F.scaled_dot_product_attention(q, k, v, attn_mask=mask)
        x = x + self.output(h.transpose(1, 2).reshape(batch, length, 256))
        up, gate = self.up_gate(self.post(x)).chunk(2, -1)
        return x + self.down(up * F.silu(gate))


class Encoder(nn.Module):
    def __init__(self, size=24000, max_seq_len=256, sep_id=None):
        super().__init__()
        self.sep_id = sep_id
        self.word = nn.Embedding(size, 128)
        self.project = nn.Linear(128, 256, bias=False)
        self.pos = nn.Embedding(16, 32)
        self.dep = nn.Embedding(24, 32)
        self.depth = nn.Embedding(5, 8)
        self.structure = nn.Linear(72, 256, bias=False)
        self.segment = nn.Embedding(3, 256)
        nn.init.zeros_(self.segment.weight)
        self.layers = nn.ModuleList(Block() for _ in range(8))
        self.norm = RMSNorm()
        angles = torch.outer(torch.arange(max_seq_len), 10000 ** (-torch.arange(32) / 32))
        self.register_buffer("cos", angles.cos())
        self.register_buffer("sin", angles.sin())

    def forward(self, tokens, attn_mask=None, anchors=False):
        word, pos, dep, depth = tokens.unbind(-1)
        features = torch.cat((self.pos(pos), self.dep(dep), self.depth(depth)), dim=-1)
        x = self.project(self.word(word)) + self.structure(features)
        if self.sep_id is not None:
            seg = torch.cumsum((word == self.sep_id).to(torch.long), dim=-1).clamp(max=2)
            x = x + self.segment(seg)
        length = x.shape[1]
        states = []
        for i, layer in enumerate(self.layers):
            x = layer(x, self.cos[:length], self.sin[:length], attn_mask)
            if anchors and i in (2, 5):
                states.append(x)
        return states + [self.norm(x)] if anchors else self.norm(x)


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


class SenseHeadSwiGLU(nn.Module):
    """保持 [N, width*4] -> [N, 256] 外部 ONNX 协议的残差 SwiGLU 分类头。"""

    def __init__(self, width=256, hidden=512, dropout=0.15):
        super().__init__()
        in_dim = width * 4
        self.norm_in = nn.LayerNorm(in_dim)
        self.up_gate = nn.Linear(in_dim, hidden * 2)
        self.drop = nn.Dropout(dropout)
        self.down = nn.Linear(hidden, 256)
        self.residual = nn.Linear(in_dim, 256, bias=False)
        self.norm_out = nn.LayerNorm(256)
        self.out = nn.Linear(256, 256)

    def forward(self, x):
        h_in = self.norm_in(x)
        up, gate = self.up_gate(h_in).chunk(2, dim=-1)
        h = self.down(self.drop(up * F.silu(gate))) + self.residual(h_in)
        return self.out(self.norm_out(h))


class Heads(nn.Module):
    def __init__(self, width=256, sense_head="mlp"):
        super().__init__()
        if sense_head == "swiglu":
            self.sense = SenseHeadSwiGLU(width=width)
        else:
            self.sense = nn.Sequential(
                nn.LayerNorm(width * 4),
                nn.Linear(width * 4, 256),
                nn.SiLU(),
                nn.Dropout(0.1),
                nn.Linear(256, 256),
            )
        self.attachment = Attachment(width)


class Student(nn.Module):
    def __init__(
        self,
        size=24000,
        modern=None,
        *,
        eager=False,
        dropout=0.05,
        sense_head="mlp",
        sep_id=None,
        max_seq_len=256,
    ):
        super().__init__()
        if modern:
            from prune_modernbert import ModernEncoder
            self.encoder = ModernEncoder(
                modern,
                attn_implementation="eager" if eager else "sdpa",
                dropout=0.0 if eager else dropout,
                sep_id=sep_id,
            )
        else:
            self.encoder = Encoder(size, max_seq_len=max_seq_len, sep_id=sep_id)
        self.heads = Heads(256, sense_head=sense_head)
