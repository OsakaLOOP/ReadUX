"""按句分片。词素区间使用句内坐标，候选按原顺序存储。"""
import argparse
from collections import Counter, defaultdict
from dataclasses import replace
from functools import lru_cache
from pathlib import Path
import random

import torch
from transformers import AutoConfig, AutoTokenizer
from dataset import extract_surface_highlights, groups, index_slots, option, write
from export import catalog_slots, encode, needs_bidirectional_context, train_tokenizer

FUNCTIONAL_NOUN_STOPLIST = frozenset({
    "こと", "事", "もの", "物", "ため", "為", "よう", "様", "わけ", "訳", "はず", "筈",
    "ところ", "所", "まま", "ほう", "方", "うち", "内", "たび", "度", "とき", "時",
    "たち", "達", "など", "等", "さん", "くん", "ちゃん", "以上", "以下", "以内", "以外",
})


def is_katakana_text(text):
    has_kata = False
    for ch in text:
        if ("\u30a1" <= ch <= "\u30f6") or ch in ("ー", "ヽ", "ヾ"):
            has_kata = True
        else:
            return False
    return has_kata


def to_katakana_surface(tok):
    """为普通名词（upos=0）生成片假名表记变体：优先使用 UniDic reading，其次转换纯平假名。"""
    if tok.get("upos") != 0:
        return None
    surf = tok.get("surface") or ""
    if len(surf) < 2 or surf in FUNCTIONAL_NOUN_STOPLIST or is_katakana_text(surf):
        return None
    has_kanji_or_hira = any(
        ("\u3041" <= ch <= "\u3096") or ("\u4e00" <= ch <= "\u9fff")
        for ch in surf
    )
    if not has_kanji_or_hira:
        return None
    reading = (tok.get("reading") or "").strip()
    if len(reading) >= 2 and is_katakana_text(reading) and reading != surf:
        return reading
    if all(("\u3041" <= ch <= "\u3096") or ch == "ー" for ch in surf):
        converted = "".join(
            chr(ord(ch) + 0x60) if "\u3041" <= ch <= "\u3096" else ch
            for ch in surf
        )
        if converted != surf:
            return converted
    return None


def augment_katakana_group(group, rng):
    """为含可转换普通名词论元的训练集句组构造一条片假名表记增强副本（仅限 train）。"""
    sent = group[0].sentence
    tokens = sent.get("tokens") or []
    start = int(sent.get("morpheme_start") or 0)
    dep_indices = set()
    for r in group:
        rng_pair = r.point.get("dep_morpheme_range")
        if rng_pair and len(rng_pair) >= 2:
            lo = max(0, int(rng_pair[0]) - start)
            hi = min(len(tokens), int(rng_pair[1]) - start)
            dep_indices.update(range(lo, hi))

    candidates = {}
    for idx, tok in enumerate(tokens):
        kata = to_katakana_surface(tok)
        if kata is not None:
            candidates[idx] = kata

    target_dep = [idx for idx in sorted(dep_indices) if idx in candidates]
    if not target_dep:
        return None

    chosen = set(target_dep)
    for idx in candidates:
        if idx not in chosen and rng.random() < 0.35:
            chosen.add(idx)

    new_tokens = [dict(t) for t in tokens]
    for idx in chosen:
        new_tokens[idx]["surface"] = candidates[idx]
    new_sent = dict(sent)
    new_sent["tokens"] = new_tokens
    new_sent["sentence_text"] = "".join(t.get("surface", "") for t in new_tokens)
    return [
        replace(
            r,
            sentence=new_sent,
            origin="augment",
            provenance="script_aug",
            text_source="synthetic",
        )
        for r in group
    ]


def apply_katakana_augmentation(train_groups, seed=42):
    rng = random.Random(seed)
    augmented = []
    for group in train_groups:
        augmented.append(group)
        aug = augment_katakana_group(group, rng)
        if aug is not None:
            augmented.append(aug)
    return augmented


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


def encode_teacher_only_morphemes(sentence, bidirectional=False):
    """在 --teacher-only 模式下构造轻量词素结构张量，无需学生分词器。"""
    rows = [[0, 0, 0, 0]]
    spans = []
    for token in sentence["tokens"][:160]:
        start = len(rows)
        rows.append([0, token["upos"], token["deprel"], token["quote_depth"]])
        spans.append((start, len(rows)))
    prev = [t["surface"] for t in (sentence.get("previous_tokens") or [])[-32:]]
    nxt = [t["surface"] for t in (sentence.get("next_tokens") or [])[:32]]
    if bidirectional:
        if not prev and sentence.get("prev_sentence"):
            prev = [sentence["prev_sentence"]]
        if not nxt and sentence.get("next_sentence"):
            nxt = [sentence["next_sentence"]]
    return torch.tensor([rows]), spans, prev, nxt


def has_split(data_dir, split_name):
    return (data_dir / f"{split_name}.jsonl").exists() or (data_dir / f"{split_name}.jsonl.gz").exists()


def is_train_only_row(r):
    return (
        r.book_id == "synthetic"
        or r.text_source == "synthetic"
        or r.provenance == "llm_synth"
        or r.origin == "manual"
    )


def split_internal_val(train_groups, val_ratio=0.10):
    """Formal 模式下从 train 内部按整书/整作者切出约 10% 作为内部 val，保持 calibration 纯净。"""
    eligible = []
    pinned = []
    for g in train_groups:
        if any(is_train_only_row(r) for r in g):
            pinned.append(g)
        else:
            eligible.append(g)
    total_pts = sum(len(g) for g in train_groups)
    elig_pts = sum(len(g) for g in eligible)
    target_pts = max(1, round(total_pts * val_ratio))
    if elig_pts < 20:
        return train_groups, []

    by_book = defaultdict(list)
    for idx, g in enumerate(eligible):
        b = (g[0].book_id or "").strip() or f"__sent_{idx}"
        by_book[b].append(idx)

    book_keys = list(by_book.keys())
    rng = random.Random(42)
    rng.shuffle(book_keys)
    # 优先选体量适中的整书，避免单本巨书把整个 val 撑爆
    book_keys.sort(key=lambda b: abs(sum(len(eligible[i]) for i in by_book[b]) - target_pts))

    val_idx = set()
    val_pts = 0
    for b in book_keys:
        b_pts = sum(len(eligible[i]) for i in by_book[b])
        if val_pts + b_pts <= max(target_pts * 1.35, target_pts + 10) and elig_pts - (val_pts + b_pts) >= 20:
            val_idx.update(by_book[b])
            val_pts += b_pts
            if val_pts >= target_pts:
                break

    if val_pts < target_pts * 0.5:
        rest = [i for i in range(len(eligible)) if i not in val_idx]
        rng.shuffle(rest)
        for i in rest:
            if val_pts >= target_pts or elig_pts - (val_pts + len(eligible[i])) < 20:
                break
            val_idx.add(i)
            val_pts += len(eligible[i])

    if not val_idx:
        return train_groups, []
    new_train = pinned + [g for i, g in enumerate(eligible) if i not in val_idx]
    new_val = [g for i, g in enumerate(eligible) if i in val_idx]
    return new_train, new_val


def parse_layer_indices(raw):
    if not raw:
        return None
    return [int(x.strip()) for x in str(raw).split(",") if x.strip()]


def main():
    p = argparse.ArgumentParser()
    p.add_argument("data", type=Path)
    p.add_argument("out", type=Path)
    p.add_argument("--validation", action="store_true")
    p.add_argument("--matcher", type=Path)
    p.add_argument("--backbone", default="sbintuitions/modernbert-ja-310m")
    p.add_argument("--route", choices=["A", "B", "AB"], default="AB")
    p.add_argument("--vocab", type=int, default=32000)
    p.add_argument("--layers", type=int, default=None, help="Route A 剪层数量（默认保留全部 10 层）")
    p.add_argument("--layer-indices", type=str, default=None, help="显式指定保留层索引，逗号分隔，如 0,1,2,3,5,7,9")
    p.add_argument("--teacher-only", action="store_true", help="仅准备教师 train/val 分片用于多教师对比")
    p.add_argument("--katakana-aug", action="store_true", default=True, help="在训练集启用普通名词片假名表记增强（默认开启）")
    p.add_argument("--no-katakana-aug", dest="katakana_aug", action="store_false", help="关闭训练集片假名表记增强")
    p.add_argument("--min-slot-support", type=int, default=3)
    p.add_argument("--min-cat-support", type=int, default=20)
    args = p.parse_args()
    if args.vocab < 1000:
        raise ValueError("--vocab 至少应为 1000")
    layer_indices = parse_layer_indices(args.layer_indices)

    out = args.out
    out.mkdir(exist_ok=True, parents=True)
    keys = catalog_slots(path=args.matcher)
    slots = index_slots(keys)

    formal_internal_val = False
    if args.validation:
        val_split = "val" if has_split(args.data, "val") else "validation"
        eval_split = "validation"
    else:
        if has_split(args.data, "val"):
            val_split = "val"
        else:
            val_split = "train_internal_val"
            formal_internal_val = True
        eval_split = "calibration"

    _, teacher, teacher_info = load_teacher_tokenizer(args.backbone)
    meta = dict(
        backbone=args.backbone,
        slots=keys,
        cls_id=1,
        sep_id=2,
        max_seq_len=256,
        student_pad_id=0,
        route=args.route,
        modern=None,
        val_split=val_split,
        validation=eval_split,
        formal_internal_val=formal_internal_val,
        **teacher_info,
    )
    path = args.data / "surfaces.txt"

    preloaded = {}
    if formal_internal_val:
        all_train_groups = list(groups(args.data, "train", slots))
        tr_groups, iv_groups = split_internal_val(all_train_groups, val_ratio=0.10)
        if iv_groups:
            preloaded["train"] = tr_groups
            preloaded["val"] = iv_groups
            print(
                f"Formal 模式已从 train 内部切分 val: train={sum(len(g) for g in tr_groups)} "
                f"val={sum(len(g) for g in iv_groups)}（calibration 保持纯净用于校准）",
                flush=True,
            )
        else:
            meta["val_split"] = "calibration"
            meta["formal_internal_val"] = False
            val_split = "calibration"

    if "train" not in preloaded:
        preloaded["train"] = list(groups(args.data, "train", slots))
    if args.katakana_aug:
        raw_train_n = len(preloaded["train"])
        preloaded["train"] = apply_katakana_augmentation(preloaded["train"], seed=42)
        print(
            f"训练集片假名表记增强: {raw_train_n} -> {len(preloaded['train'])} 句组",
            flush=True,
        )

    def surfaces():
        if path.exists():
            with path.open(encoding="utf8") as f:
                yield from (line.rstrip("\r\n") for line in f)
        for group in preloaded["train"]:
            yield from (t["surface"] for t in group[0].sentence["tokens"])
        if not path.exists():
            for group in groups(args.data, "unlabeled_distill", slots):
                yield from (t["surface"] for t in group[0].sentence["tokens"])

    tokenizer = tok_a = other = alt = None
    if not args.teacher_only:
        print("准备分词器", args.route, flush=True)
        if args.route == "A":
            from prune_modernbert import prune
            tokenizer = prune(surfaces(), args.vocab, meta, out, layers=args.layers, layer_indices=layer_indices)
        else:
            tokenizer = train_tokenizer(surfaces())
        if args.route == "AB":
            from prune_modernbert import prune
            alt = out / "A"
            alt.mkdir(exist_ok=True)
            other = dict(meta, route="A")
            tok_a = prune(surfaces(), args.vocab, other, alt, layers=args.layers, layer_indices=layer_indices)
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
        stream = preloaded[name] if name in preloaded else groups(args.data, split, slots)
        counts = Counter()
        shard = []
        shard_meta = []
        files = []
        for group in stream:
            sent = group[0].sentence
            extra = ()
            want_bidir = any(needs_bidirectional_context(r.category) for r in group)
            if args.teacher_only:
                tokens, spans, prev, nxt = encode_teacher_only_morphemes(sent, bidirectional=want_bidir)
            else:
                tokens, spans, prev, nxt = encode(
                    tokenizer,
                    sent,
                    with_context=True,
                    cls_id=meta["cls_id"],
                    sep_id=meta.get("sep_id"),
                    max_seq_len=meta["max_seq_len"],
                    bidirectional=want_bidir,
                )
                if args.route == "AB":
                    ta, sa, pa, na = encode(
                        tok_a,
                        sent,
                        with_context=True,
                        cls_id=other["cls_id"],
                        sep_id=other.get("sep_id"),
                        max_seq_len=other["max_seq_len"],
                        bidirectional=want_bidir,
                    )
                    spans = spans[:len(sa)]
                    prev = prev[-min(len(prev), len(pa)):] if prev and pa else []
                    nxt = nxt[:min(len(nxt), len(na))] if nxt and na else []
                    extra = (ta[0].int(), torch.tensor(sa[:len(spans)], dtype=torch.int16))
            counts["sentences"] += 1
            counts["truncated"] += len(spans) < len(sent["tokens"])
            counts["tokens"] += tokens.size(1) - 1
            if not args.teacher_only and args.route == "B":
                ids_col = tokens[0, :, 0]
                counts["bytes"] += int(((ids_col >= 3) & (ids_col < 259)).sum())
            # 教师输入同窗对齐：[CLS] prev [SEP] curr [SEP] next [SEP]（优先保本句，总长 <= 512）
            ids = [cls_id]
            if prev:
                prev_ids = []
                for word in prev:
                    prev_ids.extend(pieces(word))
                ids.extend(prev_ids[-96:])
                ids.append(sep_id)
            ts = []
            max_curr_end = 512 - (2 if nxt else 1)
            for token in sent["tokens"][:len(spans)]:
                start = len(ids)
                ids.extend(pieces(token["surface"]))
                if len(ids) > max_curr_end:
                    del ids[start:]
                    break
                ts.append([start, len(ids)])
            ids.append(sep_id)
            if nxt and len(ids) + 1 < 512:
                next_ids = []
                for word in nxt:
                    next_ids.extend(pieces(word))
                room = 512 - len(ids) - 1
                if room > 0 and next_ids:
                    ids.extend(next_ids[:min(96, room)])
                    ids.append(sep_id)
            pts = []
            pts_meta = []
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
                dep_surface, head_surface, marked_text = extract_surface_highlights(sent, r.point)
                if name != "pool":
                    idx = len(audit)
                    gold_key = option(r, label)
                    if name == "train":
                        if r.origin != "augment":
                            slot_train_counts[gold_key] += 1
                            category_train_counts[r.category] += 1
                        else:
                            counts["augmented_points"] += 1
                    audit.append(dict(
                        id=r.sample_id,
                        text=sent["sentence_text"],
                        marked_text=marked_text,
                        dep_surface=dep_surface,
                        head_surface=head_surface,
                        category=r.category,
                        target=r.point.get("target_char_range"),
                        origin=r.origin,
                        provenance=r.provenance,
                        text_source=r.text_source,
                        channel=r.channel,
                        eval_scope=r.eval_scope,
                        book_id=r.book_id,
                        author=r.author,
                        gold=gold_key,
                        default=option(r, r.fallback) if r.fallback is not None else None,
                    ))
                pts.append([
                    a - start, b - start, c - start, d - start,
                    int(bool(r.point["head_morpheme_range"])),
                    label, idx, *legal, *([-1] * (max_slots - len(legal))),
                ])
                pts_meta.append((r.category, dep_surface, head_surface, marked_text))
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
                shard_meta.append(dict(
                    prev=prev,
                    nxt=nxt,
                    surfaces=[t["surface"] for t in sent["tokens"][:len(ts)]],
                    text=sent["sentence_text"],
                    pts=pts_meta,
                ))
            if len(shard) == 4096:
                fname = f"{name}-{len(files)}.pt"
                files.append(fname)
                torch.save(shard, out / fname)
                if not args.teacher_only:
                    write(out / f"meta-{fname}.json", shard_meta)
                shard = []
                shard_meta = []
                print(name, dict(counts), flush=True)
        if shard:
            fname = f"{name}-{len(files)}.pt"
            files.append(fname)
            torch.save(shard, out / fname)
            if not args.teacher_only:
                write(out / f"meta-{fname}.json", shard_meta)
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
