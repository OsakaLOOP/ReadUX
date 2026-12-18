"""冻结教师，每个分片只推理一次。"""
import json
import torch
from dataset import write
from infer_teacher_soft import Teacher, DEVICE, BF16, batches, move, forward
from train_teacher import arguments, load


@torch.inference_mode()
def main():
    args, meta = arguments("cache")
    out = args.out
    use_structure = bool(meta.get("teacher_structure", False))
    teacher_pad_id = int(meta.get("teacher_pad_id", 0))
    teacher = Teacher(meta["backbone"], use_structure=use_structure, dropout=0.0)
    saved = load(out / "teacher_best.pt")
    teacher.load_state_dict(saved["teacher"])
    teacher.to(DEVICE).eval()
    if BF16:
        teacher.bfloat16()
    hidden_size = int(getattr(teacher.encoder.config, "hidden_size", meta.get("teacher_hidden_size", 768)))
    if meta.get("teacher_hidden_size") != hidden_size:
        meta["teacher_hidden_size"] = hidden_size
        write(out / "corpus.json", meta)
        alt_corpus = out / "A" / "corpus.json"
        if alt_corpus.exists():
            alt_meta = json.loads(alt_corpus.read_text("utf8"))
            alt_meta["teacher_hidden_size"] = hidden_size
            write(alt_corpus, alt_meta)

    compact = args.align_mode == "point_span"
    (out / "cache_mode.txt").write_text(args.align_mode, encoding="utf8")
    audit = json.loads((out / "audit_rows.json").read_text("utf8"))
    suspects = []
    same_family_modern = "modernbert" in meta["backbone"].lower()
    for split in ("train", "pool"):
        anchors = not compact and ((split == "pool" and meta["route"] in ("B", "AB")) or same_family_modern)
        for file in meta["stats"][split]["files"]:
            rows = sorted(load(out / file), key=lambda r: len(r[2]))
            cache = []
            for b in batches(rows, args, True, shuffle=False, pad_id=teacher_pad_id):
                with torch.autocast(DEVICE, dtype=torch.bfloat16, enabled=BF16):
                    scores, w = forward(teacher, move(b), True, anchors, compact)
                counts = torch.bincount(b["pi"]).tolist()
                if split == "train":
                    prob = scores.softmax(1).cpu()
                    for p, dist in zip(b["p"].tolist(), prob):
                        label, idx = p[5:7]
                        k = int(dist.argmax())
                        if k != label:
                            suspects.append(dict(
                                audit[idx],
                                prediction=meta["slots"][p[7 + k]],
                                margin=float(dist[k] - dist[label]),
                            ))
                targets = w.half().cpu().split(counts if compact else b["lengths"].tolist())
                for soft, target in zip(scores.half().cpu().split(counts), targets):
                    row = rows[len(cache)]
                    cache.append((*row[:2], None, None, row[4], soft, target, *row[5:]))
            torch.save(cache, out / ("soft-" + file))
            print("教师缓存", file, len(rows), "句", "anchors=" + str(anchors), flush=True)
    write(out / "teacher_review.json", sorted(suspects, key=lambda x: -x["margin"])[:50])


if __name__ == "__main__":
    main()
