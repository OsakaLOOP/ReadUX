"""按句分片。词素区间使用句内坐标，候选按原顺序存储。"""
import argparse
from collections import Counter
from functools import lru_cache
from pathlib import Path

import torch
from transformers import AutoConfig, AutoTokenizer
from dataset import groups, index_slots, option, write
from export import catalog_slots, encode, train_tokenizer


def load_teacher_tokenizer(backbone):
    cfg = AutoConfig.from_pretrained(backbone)
    lower = backbone.lower()
    is_tohoku_bert = getattr(cfg, "model_type", "") == "bert" and (
        "tohoku-nlp" in lower
        or "bert-base-japanese" in lower
        or "bert-large-japanese" in lower
    )
    if is_tohoku_bert:
        tok = AutoTokenizer.from_pretrained(backbone, use_fast=False, do_word_tokenize=False)
    else:
        tok = AutoTokenizer.from_pretrained(backbone)
    cls_id = tok.cls_token_id if tok.cls_token_id is not None else tok.bos_token_id
    sep_id = tok.sep_token_id if tok.sep_token_id is not None else tok.eos_token_id
    pad_id = tok.pad_token_id if tok.pad_token_id is not None else 0
    unk_id = tok.unk_token_id if tok.unk_token_id is not None else 0
    if cls_id is None or sep_id is None:
        raise ValueError(f"无法为教师分词器 {backbone} 确定 cls/sep token id")
    info = dict(
        teacher_cls_id=int(cls_id),
        teacher_sep_id=int(sep_id),
        teacher_pad_id=int(pad_id),
        teacher_unk_id=int(unk_id),
        teacher_hidden_size=int(getattr(cfg, "hidden_size", 768)),
        teacher_layers=int(getattr(cfg, "num_hidden_layers", 12)),
    )
    return cfg, tok, info


def encode_teacher_only_morphemes(sentence):
    """在 --teacher-only 模式下构造轻量词素结构张量，无需学生分词器。"""
    rows = [[0, 0, 0, 0]]
    spans = []
    for token in sentence["tokens"][:127]:
        start = len(rows)
        rows.append([0, token["upos"], token["deprel"], token["quote_depth"]])
        spans.append((start, len(rows)))
    prev = [t["surface"] for t in sentence["previous_tokens"][-16:]]
    return torch.tensor([rows]), spans, prev


def has_split(data_dir, split_name):
    return (data_dir / f"{split_name}.jsonl").exists() or (data_dir / f"{split_name}.jsonl.gz").exists()


def main():
    p = argparse.ArgumentParser()
    p.add_argument("data", type=Path)
    p.add_argument("out", type=Path)
    p.add_argument("--validation", action="store_true")
    p.add_argument("--matcher", type=Path)
    p.add_argument("--backbone", default="sbintuitions/modernbert-ja-310m")
    p.add_argument("--route", choices=["A", "B", "AB"], default="AB")
    p.add_argument("--vocab", type=int, default=24000, choices=[24000, 32000])
    p.add_argument("--layers", type=int, default=None, help="Route A 剪层数量（默认保留全部 10 层）")
    p.add_argument("--teacher-only", action="store_true", help="仅准备教师 train/val 分片用于多教师对比")
    p.add_argument("--min-slot-support", type=int, default=3)
    p.add_argument("--min-cat-support", type=int, default=20)
    args = p.parse_args()
    out = args.out
    out.mkdir(exist_ok=True, parents=True)
    keys = catalog_slots(path=args.matcher)
    slots = index_slots(keys)

    if args.validation:
        val_split = "val" if has_split(args.data, "val") else "validation"
        eval_split = "validation"
    else:
        val_split = "calibration"
        eval_split = "calibration"

    _, teacher, teacher_info = load_teacher_tokenizer(args.backbone)
    meta = dict(
        backbone=args.backbone,
        slots=keys,
        cls_id=1,
        student_pad_id=0,
        route=args.route,
        modern=None,
        val_split=val_split,
        validation=eval_split,
        **teacher_info,
    )
    path = args.data / "surfaces.txt"

    def surfaces():
        if path.exists():
            with path.open(encoding="utf8") as f:
                yield from (line.rstrip("\r\n") for line in f)
        for split in (["train"] if path.exists() else ["train", "unlabeled_distill"]):
            for group in groups(args.data, split, slots):
                yield from (t["surface"] for t in group[0].sentence["tokens"])

    tokenizer = tok_a = other = alt = None
    if not args.teacher_only:
        print("准备分词器", args.route, flush=True)
        if args.route == "A":
            from prune_modernbert import prune
            tokenizer = prune(surfaces(), args.vocab, meta, out, layers=args.layers)
        else:
            tokenizer = train_tokenizer(surfaces())
        if args.route == "AB":
            from prune_modernbert import prune
            alt = out / "A"
            alt.mkdir(exist_ok=True)
            other = dict(meta, route="A")
            tok_a = prune(surfaces(), args.vocab, other, alt, layers=args.layers)
            tok_a.save(str(alt / "tokenizer.json"))
            other["size"] = tok_a.get_vocab_size()
            meta["route"] = "B"
        tokenizer.save(str(out / "tokenizer.json"))
        meta["size"] = tokenizer.get_vocab_size()
        print("词表", meta["size"], "教师", args.backbone, teacher_info, flush=True)
    else:
        meta["size"] = 0
        print("仅准备教师分片", args.backbone, teacher_info, flush=True)

    unk_id = teacher_info["teacher_unk_id"]
    cls_id = teacher_info["teacher_cls_id"]
    sep_id = teacher_info["teacher_sep_id"]

    @lru_cache(maxsize=131072)
    def pieces(surface):
        return teacher.encode(surface, add_special_tokens=False) or [unk_id]

    stats, audit = {}, []
    slot_train_counts = Counter()
    category_train_counts = Counter()
    max_slots = max(map(len, slots.values()))
    split_specs = (("train", "train"), ("val", val_split))
    if not args.teacher_only:
        split_specs = split_specs + (("pool", "unlabeled_distill"),)

    for name, split in split_specs:
        stream = groups(args.data, split, slots)
        counts = Counter()
        shard = []
        files = []
        for group in stream:
            sent = group[0].sentence
            extra = ()
            if args.teacher_only:
                tokens, spans, prev = encode_teacher_only_morphemes(sent)
            else:
                tokens, spans, prev = encode(tokenizer, sent, with_context=True, cls_id=meta["cls_id"])
                if args.route == "AB":
                    ta, sa, pa = encode(tok_a, sent, with_context=True, cls_id=other["cls_id"])
                    spans = spans[:len(sa)]
                    prev = prev[-min(len(prev), len(pa)):] if prev and pa else []
                    extra = (ta[0].int(), torch.tensor(sa[:len(spans)], dtype=torch.int16))
            counts["sentences"] += 1
            counts["truncated"] += len(spans) < len(sent["tokens"])
            counts["tokens"] += tokens.size(1) - 1
            if not args.teacher_only and args.route == "B":
                ids_col = tokens[0, :, 0]
                counts["bytes"] += int(((ids_col >= 2) & (ids_col < 258)).sum())
            ids = [cls_id]
            for word in prev:
                ids.extend(pieces(word))
            ts = []
            for token in sent["tokens"][:len(spans)]:
                start = len(ids)
                ids.extend(pieces(token["surface"]))
                if len(ids) >= 512:
                    del ids[start:]
                    break
                ts.append([start, len(ids)])
            ids.append(sep_id)
            pts = []
            for r in group:
                a, b = r.point["dep_morpheme_range"]
                c, d = r.point["head_morpheme_range"] or [a, b]
                start = sent["morpheme_start"]
                if not (start <= a < b <= start + len(ts) and start <= c < d <= start + len(ts)):
                    counts["outside"] += 1
                    continue
                legal = [slots[r.category][v["global_slot_key"]] for v in r.point["options"]]
                label = -1 if r.label is None else r.label
                idx = -1
                if name != "pool":
                    idx = len(audit)
                    gold_key = option(r, label)
                    if name == "train":
                        slot_train_counts[gold_key] += 1
                        category_train_counts[r.category] += 1
                    audit.append(dict(
                        id=r.sample_id,
                        text=sent["sentence_text"],
                        category=r.category,
                        target=r.point["target_char_range"],
                        origin=r.origin,
                        provenance=r.provenance,
                        text_source=r.text_source,
                        channel=r.channel,
                        eval_scope=r.eval_scope,
                        gold=gold_key,
                        default=option(r, r.fallback) if r.fallback is not None else None,
                    ))
                pts.append([
                    a - start, b - start, c - start, d - start,
                    int(bool(r.point["head_morpheme_range"])),
                    label, idx, *legal, *([-1] * (max_slots - len(legal))),
                ])
            if pts:
                counts["points"] += len(pts)
                shard.append((
                    tokens[0].int(),
                    torch.tensor(spans[:len(ts)], dtype=torch.int16),
                    torch.tensor(ids, dtype=torch.int32),
                    torch.tensor(ts, dtype=torch.int16),
                    torch.tensor(pts, dtype=torch.int32),
                    *extra,
                ))
            if len(shard) == 4096:
                files.append(f"{name}-{len(files)}.pt")
                torch.save(shard, out / files[-1])
                shard = []
                print(name, dict(counts), flush=True)
        if shard:
            files.append(f"{name}-{len(files)}.pt")
            torch.save(shard, out / files[-1])
        stats[name] = dict(
            counts,
            files=files,
            byte_rate=counts["bytes"] / max(1, counts["tokens"]),
            truncation_rate=counts["truncated"] / max(1, counts["sentences"]),
        )
        print(name, stats[name], flush=True)

    active_slots = [
        k for k in keys
        if slot_train_counts[k] >= args.min_slot_support
        and category_train_counts[k.split("::", 1)[0]] >= args.min_cat_support
    ]
    active_categories = sorted({
        c for c, n in category_train_counts.items()
        if n >= args.min_cat_support and sum(1 for k in active_slots if k.startswith(c + "::")) >= 2
    })
    active_info = dict(
        active_slots=active_slots,
        active_slot_count=len(active_slots),
        active_categories=active_categories,
        active_category_count=len(active_categories),
        min_slot_support=args.min_slot_support,
        min_cat_support=args.min_cat_support,
        slot_train_counts=dict(sorted(slot_train_counts.items())),
        category_train_counts=dict(sorted(category_train_counts.items())),
    )
    print(f"活跃类别 {len(active_categories)}/{len(slots)}，活跃槽位 {len(active_slots)}/{len(keys)}", flush=True)
    write(out / "audit_rows.json", audit)
    write(out / "corpus.json", dict(meta, stats=stats, **active_info))
    if not args.teacher_only and args.route == "AB":
        write(alt / "corpus.json", dict(other, stats=stats, shared=True, **active_info))


if __name__ == "__main__":
    main()
