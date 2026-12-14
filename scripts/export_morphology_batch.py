"""导出 morphology-review 首批规则的清洗前配置快照（不含审批状态与清洗后内容），供外部批量处理。"""

import argparse
import copy
from datetime import datetime, timezone
import json
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parents[1]
DEFAULT_INPUT_PATH = ROOT / "data" / "validation" / "morphology_review_queue.json"
DEFAULT_OUTPUT_PATH = ROOT / "data" / "validation" / "morphology_batch_01_export.json"
EXPORT_SCHEMA = "readux.morphology-batch-export.v1"


def extract_before_config_item(item: dict[str, Any]) -> dict[str, Any]:
    """提取单条规则的标识元信息与清洗前配置快照，剔除审批字段与清洗后内容。"""
    before = item.get("before") or {}
    return {
        "id": item.get("id"),
        "order": item.get("order"),
        "category": item.get("category"),
        "file": item.get("file"),
        "score": item.get("score"),
        "grade": item.get("grade"),
        "issues": copy.deepcopy(item.get("issues") or []),
        "operator": copy.deepcopy(before.get("operator")),
        "rules": copy.deepcopy(before.get("rules")),
        "paths": copy.deepcopy(before.get("paths")),
        "explanation": copy.deepcopy(before.get("explanation")),
    }


def build_batch_export_payload(queue_data: dict[str, Any], limit: int = 50) -> dict[str, Any]:
    """构建首批规则清洗前配置的批量导出 JSON 结构。"""
    raw_items = queue_data.get("items") or []
    selected = raw_items[:limit] if limit > 0 else raw_items
    exported_items = [extract_before_config_item(item) for item in selected]
    return {
        "schema": EXPORT_SCHEMA,
        "exported_at": datetime.now(timezone.utc).isoformat().replace("+00:00", "Z"),
        "source_schema": queue_data.get("schema", ""),
        "total": len(exported_items),
        "items": exported_items,
    }


def main() -> None:
    parser = argparse.ArgumentParser(description="导出 morphology-review 首批规则的清洗前配置快照为单个 JSON。")
    parser.add_argument("--input", type=Path, default=DEFAULT_INPUT_PATH, help="输入队列 JSON 文件路径")
    parser.add_argument("--output", type=Path, default=DEFAULT_OUTPUT_PATH, help="导出 JSON 文件路径")
    parser.add_argument("--limit", type=int, default=50, help="导出条数上限（默认 50，传 0 表示全部）")
    args = parser.parse_args()

    queue_data = json.loads(args.input.read_text(encoding="utf-8"))
    payload = build_batch_export_payload(queue_data, limit=args.limit)

    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(f"{json.dumps(payload, ensure_ascii=False, indent=2)}\n", encoding="utf-8")
    print(f"已导出 {payload['total']} 条清洗前配置至: {args.output}")


if __name__ == "__main__":
    main()
