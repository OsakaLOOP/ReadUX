"""按标注工作台的集合读取样本，标签索引与 System 1 分类头顺序一致。"""
import json
import gzip
import random
from dataclasses import dataclass
from itertools import islice
from pathlib import Path


def examples(directory, split):
    with (Path(directory) / f"{split}.jsonl").open(encoding="utf-8") as stream:
        for line in stream:
            sample = json.loads(line)
            point = sample["point"]
            key = "candidate_heads" if point["kind"] == "repair_attachment" else "options"
            ids = [item["option_id"] for item in point[key]]
            scores = sample.get("confidence_scores")
            yield (sample["sentence"], point, ids.index(sample["selected_option_id"]),
                   [scores.get(i, 0.0) for i in ids] if scores else None)


@dataclass
class Row:
    sentence: dict
    point: dict
    category: str
    provenance: str
    origin: str
    eval_scope: str
    rule_id: str | None
    fallback: int | None
    label: int | None


def rows(root, split, slots):
    path = root / (split + ".jsonl")
    if not path.exists():
        path = path.with_suffix(".jsonl.gz")
    if split == "unlabeled_distill" and not path.exists():
        return
    opener = gzip.open if path.suffix == ".gz" else open
    skipped_mismatch = skipped_nonhuman = 0
    with opener(path, "rt", encoding="utf-8") as stream:
        for line in stream:
            sample = json.loads(line)
            point = sample["point"]
            if point["kind"] != "select_sense" or point["initial_tier"] != "fast_local":
                continue
            options = point["options"]
            keys = [o.get("global_slot_key") or "" for o in options]
            if not keys:
                skipped_mismatch += 1
                continue
            category = keys[0].split("::")[0]
            if category not in slots or any(k not in slots[category] for k in keys):
                skipped_mismatch += 1
                continue
            provenance, origin = sample.get("provenance"), sample.get("origin")
            if split in ("calibration", "blind_test") and provenance != "human":
                skipped_nonhuman += 1
                continue
            label = None
            if split != "unlabeled_distill":
                selected = sample.get("selected_option_id")
                if provenance == "llm_synth" and selected is None:
                    selected = sample.get("suggestion")
                label = next((i for i, o in enumerate(options) if o["option_id"] == selected), None)
                if label is None:
                    skipped_mismatch += 1
                    continue
            fallback = next((i for i, o in enumerate(options) if o["is_fallback"]), None)
            yield Row(sample["sentence"], point, category, provenance, origin, sample.get("eval_scope"),
                      sample.get("rule_id") or point["target"].get("rule_id"), fallback, label)
    if skipped_mismatch or skipped_nonhuman:
        print(f"{split} skipped_mismatch={skipped_mismatch} skipped_nonhuman={skipped_nonhuman}")


def batches(data, size):
    # 分块按长度组批，控制未标注池的内存占用。
    stream = iter(data)
    while chunk := list(islice(stream, size * 32)):
        chunk.sort(key=lambda r: len(r.sentence["tokens"]))
        offsets = list(range(0, len(chunk), size))
        random.shuffle(offsets)
        for start in offsets:
            yield chunk[start:start + size]
