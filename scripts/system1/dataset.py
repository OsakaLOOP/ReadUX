"""按标注工作台的集合读取样本，标签索引与 System 1 分类头顺序一致。"""
import json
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
