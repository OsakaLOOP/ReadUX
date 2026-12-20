"""按标注工作台的集合读取样本，标签索引与 System 1 分类头顺序一致。"""
import json
import gzip
from collections import defaultdict
try:
    from orjson import loads
except ImportError:
    from json import loads
from dataclasses import dataclass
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
    sample_id: int | None
    text_source: str = "book"
    channel: str | None = None
    book_id: str | None = None
    author: str | None = None


def extract_surface_highlights(sentence, point):
    """直接基于句内词素区间提取 dep/head 表层与高亮句，避免 unit 级字符偏移错位。"""
    tokens = sentence.get("tokens") or []
    start = int(sentence.get("morpheme_start") or 0)
    dep = point.get("dep_morpheme_range")
    head = point.get("head_morpheme_range")

    def slice_surface(rng):
        if not rng or len(rng) < 2:
            return ""
        lo = max(0, int(rng[0]) - start)
        hi = min(len(tokens), int(rng[1]) - start)
        if lo >= hi:
            return ""
        return "".join(t.get("surface", "") for t in tokens[lo:hi])

    dep_surface = slice_surface(dep)
    head_surface = slice_surface(head)
    marked_text = sentence.get("sentence_text") or ""
    if dep and len(dep) >= 2 and tokens:
        lo = max(0, int(dep[0]) - start)
        hi = min(len(tokens), int(dep[1]) - start)
        if lo < hi:
            prefix = "".join(t.get("surface", "") for t in tokens[:lo])
            mid = "".join(t.get("surface", "") for t in tokens[lo:hi])
            suffix = "".join(t.get("surface", "") for t in tokens[hi:])
            marked_text = f"{prefix}【{mid}】{suffix}"
    return dep_surface, head_surface, marked_text


def rows(root, split, slots):
    path = root / (split + ".jsonl")
    if not path.exists():
        path = path.with_suffix(".jsonl.gz")
    if split == "unlabeled_distill" and not path.exists():
        return
    opener = gzip.open if path.suffix == ".gz" else open
    skipped_mismatch = pending = 0
    with opener(path, "rb") as stream:
        for sample in map(loads, stream):
            for point in sample.get("points") or [sample["point"]]:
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
                if split in ("calibration", "blind_test", "validation", "val") and provenance == "llm_synth":
                    pending += 1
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
                text_source = sample.get("text_source") or (
                    "synthetic" if sample.get("book_id") == "synthetic" else "book"
                )
                yield Row(
                    sample["sentence"],
                    point,
                    category,
                    provenance,
                    origin,
                    sample.get("eval_scope"),
                    sample.get("rule_id") or point["target"].get("rule_id"),
                    fallback,
                    label,
                    sample.get("id"),
                    text_source,
                    sample.get("channel"),
                    sample.get("book_id"),
                    sample.get("author"),
                )
    if skipped_mismatch or pending:
        print(f"{split} skipped_mismatch={skipped_mismatch} pending={pending}")


def groups(root, split, slots):
    pending = defaultdict(list)
    for r in rows(root, split, slots):
        s = r.sentence
        key = s["sentence_text"], s["morpheme_start"], s.get("prev_sentence")
        if pending[key]:
            r.sentence = pending[key][0].sentence
        pending[key].append(r)
        if split == "unlabeled_distill" and len(pending) > 4096:
            last = pending.pop(key)
            yield from pending.values()
            pending = defaultdict(list, {key: last})
    yield from pending.values()


def index_slots(keys):
    result = {}
    for i, key in enumerate(keys):
        result.setdefault(key.split("::", 1)[0], {})[key] = i
    return result


def option(row, idx):
    return row.point["options"][idx]["global_slot_key"]


def write(path, value):
    path.write_text(json.dumps(value, ensure_ascii=False, indent=2), encoding="utf-8")
