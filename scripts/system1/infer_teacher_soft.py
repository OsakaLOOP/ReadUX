"""在线生成合法义项分数和对齐的词素向量。"""
from functools import lru_cache

import torch
from torch import nn
from torch.nn.utils.rnn import pad_sequence

from export import encode
from model import Heads

DEVICE = "cuda" if torch.cuda.is_available() else "cpu"


class Teacher(nn.Module):
    def __init__(self, name):
        super().__init__()
        from transformers import AutoModel, AutoTokenizer
        self.encoder = AutoModel.from_pretrained(name)
        self.tokenizer = AutoTokenizer.from_pretrained(name, use_fast=False, do_word_tokenize=False)
        self.heads = Heads(768)

    @lru_cache(maxsize=65536)
    def pieces(self, surface):
        return self.tokenizer.encode(surface, add_special_tokens=False) or [self.tokenizer.unk_token_id]

    def prepare(self, previous, tokens):
        # 日语 BERT 逐词素执行 WordPiece，沿用分析器给出的词界。
        ids = [self.tokenizer.cls_token_id]
        for word in previous:
            ids.extend(self.pieces(word))
        spans = []
        for token in tokens:
            start = len(ids)
            ids.extend(self.pieces(token["surface"]))
            spans.append((start, len(ids)))
        return torch.tensor(ids + [self.tokenizer.sep_token_id]), spans


def prepare(batch, tokenizer, teacher=None):
    result = []
    for row in batch:
        tokens, spans, previous = encode(tokenizer, row.sentence, with_context=True)
        start = row.sentence["morpheme_start"]
        ranges = (row.point["dep_morpheme_range"], row.point["head_morpheme_range"])
        if any(r and not start <= r[0] < r[1] <= start + len(spans) for r in ranges):
            continue
        extra = teacher.prepare(previous, row.sentence["tokens"][:len(spans)]) if teacher else ()
        if extra and len(extra[0]) > teacher.encoder.config.max_position_embeddings:
            continue
        result.append((row, tokens[0], spans, *extra))
    return result


def forward(model, items, slots, teacher=False):
    offset = 3 if teacher else 1
    inputs = [item[offset] for item in items]
    tokens = pad_sequence(inputs, batch_first=True).to(DEVICE)
    mask = torch.arange(tokens.shape[1], device=DEVICE)[None, :] < torch.tensor(
        list(map(len, inputs)), device=DEVICE)[:, None]
    with torch.autocast("cuda", dtype=torch.bfloat16, enabled=DEVICE == "cuda" and torch.cuda.is_bf16_supported()):
        hidden = (model.encoder(input_ids=tokens, attention_mask=mask).last_hidden_state
                  if teacher else model.encoder(tokens, mask))
    # 前缀和一次计算整个批次的词素均值。
    spans = [(i, a, b) for i, item in enumerate(items) for a, b in item[offset + 1]]
    i, a, b = torch.tensor(spans, device=DEVICE).T
    sums = nn.functional.pad(hidden.float().cumsum(1), (0, 0, 1, 0))
    words = (sums[i, b] - sums[i, a]) / (b - a)[:, None]
    groups = words.split([len(item[offset + 1]) for item in items])
    features, legal = [], []
    for item, group, cls in zip(items, groups, hidden.float()[:, 0]):
        row = item[0]
        start = row.sentence["morpheme_start"]
        def pool(span):
            return group[span[0] - start:span[1] - start].mean(0)
        d = pool(row.point["dep_morpheme_range"])
        h = pool(row.point["head_morpheme_range"]) if row.point["head_morpheme_range"] else cls
        features.append(torch.cat((d, h, d * h, cls)))
        legal.append([slots[row.category][o["global_slot_key"]] for o in row.point["options"]])
    scores = model.heads.sense(torch.stack(features))
    return [v[index] for v, index in zip(scores, legal)], groups


@torch.no_grad()
def infer_teacher_soft(teacher, items, slots):
    return forward(teacher, items, slots, teacher=True)
