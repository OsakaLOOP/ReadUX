"""按句分片。词素区间使用句内坐标，候选按原顺序存储。"""
import argparse
from collections import Counter
from functools import lru_cache
from pathlib import Path

import torch
from transformers import AutoTokenizer
from dataset import groups, index_slots, option, write
from export import catalog_slots, encode, train_tokenizer


def main():
    p = argparse.ArgumentParser()
    p.add_argument("data", type=Path)
    p.add_argument("out", type=Path)
    p.add_argument("--validation", action="store_true")
    p.add_argument("--matcher", type=Path)
    p.add_argument("--backbone", default="tohoku-nlp/bert-base-japanese-v3")
    p.add_argument("--route", choices=["A","B","AB"], default="B")
    p.add_argument("--vocab", type=int, default=24000, choices=[24000,32000])
    args = p.parse_args()
    out = args.out
    out.mkdir(exist_ok=True, parents=True)
    keys = catalog_slots(path=args.matcher)
    slots = index_slots(keys)
    meta = dict(backbone=args.backbone, slots=keys, cls_id=1, route=args.route, modern=None,
                validation="validation" if args.validation else "calibration")
    path = args.data / "surfaces.txt"

    def surfaces():
        if path.exists():
            with path.open(encoding="utf8") as f:
                yield from (line.rstrip("\r\n") for line in f)
        for split in (["train"] if path.exists() else ["train","unlabeled_distill"]):
            for group in groups(args.data, split, slots):
                yield from (t["surface"] for t in group[0].sentence["tokens"])

    print("准备分词器", args.route, flush=True)
    if args.route == "A":
        from prune_modernbert import prune
        tokenizer = prune(surfaces(), args.vocab, meta, out)
    else:
        tokenizer = train_tokenizer(surfaces())
    if args.route=="AB":
        from prune_modernbert import prune
        alt = out/"A"
        alt.mkdir(exist_ok=True)
        other = dict(meta,route="A")
        tok_a = prune(surfaces(),args.vocab,other,alt)
        tok_a.save(str(alt/"tokenizer.json"))
        other["size"] = tok_a.get_vocab_size()
        meta["route"] = "B"
    tokenizer.save(str(out/"tokenizer.json"))
    meta["size"] = tokenizer.get_vocab_size()
    print("词表", meta["size"], "教师", args.backbone, flush=True)
    teacher = AutoTokenizer.from_pretrained(args.backbone, use_fast=False, do_word_tokenize=False)

    @lru_cache(maxsize=131072)
    def pieces(surface):
        return teacher.encode(surface, add_special_tokens=False) or [teacher.unk_token_id]

    stats, audit = {}, []
    max_slots = max(map(len, slots.values()))
    for name, split in (("train","train"), ("val",meta["validation"]), ("pool","unlabeled_distill")):
        stream = groups(args.data, split, slots)
        counts = Counter()
        shard = []
        files = []
        for group in stream:
            sent = group[0].sentence
            tokens, spans, prev = encode(tokenizer, sent, with_context=True, cls_id=meta["cls_id"])
            extra = ()
            if args.route=="AB":
                ta,sa,pa = encode(tok_a,sent,with_context=True,cls_id=other["cls_id"])
                spans = spans[:len(sa)]
                prev = prev[-min(len(prev),len(pa)):] if prev and pa else []
                extra = (ta[0].int(),torch.tensor(sa[:len(spans)],dtype=torch.int16))
            counts["sentences"] += 1
            counts["truncated"] += len(spans) < len(sent["tokens"])
            counts["tokens"] += tokens.size(1)-1
            if args.route == "B":
                ids = tokens[0,:,0]
                counts["bytes"] += int(((ids >= 2) & (ids < 258)).sum())
            ids = [teacher.cls_token_id]
            for word in prev:
                ids.extend(pieces(word))
            ts = []
            for token in sent["tokens"][:len(spans)]:
                start = len(ids)
                ids.extend(pieces(token["surface"]))
                if len(ids) >= 512:
                    del ids[start:]
                    break
                ts.append([start,len(ids)])
            ids.append(teacher.sep_token_id)
            pts = []
            for r in group:
                a,b = r.point["dep_morpheme_range"]
                c,d = r.point["head_morpheme_range"] or [a,b]
                start = sent["morpheme_start"]
                if not (start <= a < b <= start+len(ts) and start <= c < d <= start+len(ts)):
                    counts["outside"] += 1
                    continue
                legal = [slots[r.category][v["global_slot_key"]] for v in r.point["options"]]
                label = -1 if r.label is None else r.label
                idx = -1
                if name != "pool":
                    idx = len(audit)
                    audit.append(dict(id=r.sample_id, text=sent["sentence_text"], category=r.category,
                                      target=r.point["target_char_range"], origin=r.origin, provenance=r.provenance,
                                      gold=option(r,label), default=option(r,r.fallback) if r.fallback is not None else None))
                pts.append([a-start,b-start,c-start,d-start,int(bool(r.point["head_morpheme_range"])),
                            label,idx,*legal,*([-1]*(max_slots-len(legal)))])
            if pts:
                counts["points"] += len(pts)
                shard.append((tokens[0].int(),torch.tensor(spans[:len(ts)],dtype=torch.int16),
                              torch.tensor(ids,dtype=torch.int32),torch.tensor(ts,dtype=torch.int16),
                              torch.tensor(pts,dtype=torch.int32),*extra))
            if len(shard) == 4096:
                files.append(f"{name}-{len(files)}.pt")
                torch.save(shard,out/files[-1])
                shard = []
                print(name, dict(counts), flush=True)
        if shard:
            files.append(f"{name}-{len(files)}.pt")
            torch.save(shard,out/files[-1])
        stats[name] = dict(counts,files=files,byte_rate=counts["bytes"]/max(1,counts["tokens"]),
                           truncation_rate=counts["truncated"]/max(1,counts["sentences"]))
        print(name,stats[name],flush=True)
    write(out/"audit_rows.json",audit)
    write(out/"corpus.json",dict(meta,stats=stats))
    if args.route=="AB":
        write(alt/"corpus.json",dict(other,stats=stats,shared=True))


if __name__ == "__main__":
    main()
