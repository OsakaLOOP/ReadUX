"""低上下文占用 JSON 结构与 Git Diff 摘要工具。

用于替代直接读取大体积规则/词条/快照 JSON 或其 raw git diff。
用法：
  python -X utf8 scripts/inspect_json_summary.py --file <path> [--limit 30]
  python -X utf8 scripts/inspect_json_summary.py --git-diff [rev_range] [--limit 30]
"""
from __future__ import annotations

import argparse
from collections import Counter
import json
from pathlib import Path
import subprocess
import sys
from typing import Any

ROOT = Path(__file__).resolve().parents[1]

# 常见规则/词条/用例数组字段名（按优先级识别）
ID_LIST_KEYS = ("rules", "entries", "cases", "operators", "paths", "units", "items", "examples")


def run_git(args: list[str]) -> str:
    proc = subprocess.run(
        ["git", *args],
        cwd=ROOT,
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
    )
    if proc.returncode != 0:
        raise RuntimeError(proc.stderr.strip() or f"git {' '.join(args)} failed")
    return proc.stdout


def extract_id_map(data: Any) -> tuple[str | None, dict[str, Any]]:
    """从典型规则/词条 JSON 中提取 (集合名, {id: item})。"""
    if isinstance(data, dict):
        for key in ID_LIST_KEYS:
            val = data.get(key)
            if isinstance(val, list) and val and isinstance(val[0], dict) and "id" in val[0]:
                return key, {str(item["id"]): item for item in val if isinstance(item, dict) and "id" in item}
        # 部分配置以字典键作为 ID（如 operators: { id: {...} }）
        for key in ("operators", "rules", "connection_rules", "connection_types"):
            val = data.get(key)
            if isinstance(val, dict) and val:
                return key, {str(k): v for k, v in val.items()}
    elif isinstance(data, list) and data and isinstance(data[0], dict) and "id" in data[0]:
        return "<root_list>", {str(item["id"]): item for item in data if isinstance(item, dict) and "id" in item}
    return None, {}


def summarize_json_obj(data: Any, limit: int) -> list[str]:
    lines: list[str] = []
    if isinstance(data, dict):
        meta_keys = [k for k in ("schema", "ALGORITHM_REVISION", "catalog_revision", "category", "version") if k in data]
        if meta_keys:
            meta_str = ", ".join(f"{k}={data[k]!r}" for k in meta_keys)
            lines.append(f"  meta: {meta_str}")
        top_summary = []
        for k, v in data.items():
            if isinstance(v, list):
                top_summary.append(f"{k}[{len(v)}]")
            elif isinstance(v, dict):
                top_summary.append(f"{k}{{{len(v)}}}")
            else:
                top_summary.append(k)
        lines.append(f"  keys: {', '.join(top_summary)}")
        col_name, id_map = extract_id_map(data)
        if id_map:
            ids = list(id_map.keys())
            lines.append(f"  {col_name} count={len(ids)}")
            # 按前缀或 category/kind 统计分布
            cat_counter: Counter[str] = Counter()
            for k, item in id_map.items():
                if isinstance(item, dict):
                    cat = item.get("category") or item.get("kind") or item.get("pass") or item.get("executor")
                    if cat:
                        cat_counter[str(cat)] += 1
                        continue
                prefix = k.split(".", 1)[0] if "." in k else "other"
                cat_counter[prefix] += 1
            if cat_counter:
                dist = ", ".join(f"{k}:{v}" for k, v in cat_counter.most_common(12))
                lines.append(f"  breakdown: {dist}")
            sample = ids[:limit]
            suffix = f" ... (+{len(ids) - limit} more)" if len(ids) > limit else ""
            lines.append(f"  ids: {', '.join(sample)}{suffix}")
    elif isinstance(data, list):
        lines.append(f"  root: list[{len(data)}]")
        col_name, id_map = extract_id_map(data)
        if id_map:
            ids = list(id_map.keys())
            sample = ids[:limit]
            suffix = f" ... (+{len(ids) - limit} more)" if len(ids) > limit else ""
            lines.append(f"  ids: {', '.join(sample)}{suffix}")
    else:
        lines.append(f"  root: {type(data).__name__} = {data!r}")
    return lines


def inspect_file(path_str: str, limit: int) -> None:
    p = Path(path_str)
    if not p.is_absolute():
        p = ROOT / p
    data = json.loads(p.read_text(encoding="utf-8"))
    size_kb = p.stat().st_size / 1024.0
    print(f"[FILE] {path_str} ({size_kb:.1f} KB)")
    for line in summarize_json_obj(data, limit):
        print(line)


def load_git_json(rev: str, rel_path: str) -> Any | None:
    proc = subprocess.run(
        ["git", "show", f"{rev}:{rel_path}"],
        cwd=ROOT,
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
    )
    if proc.returncode != 0:
        return None
    try:
        return json.loads(proc.stdout)
    except json.JSONDecodeError:
        return None


def load_disk_json(rel_path: str) -> Any | None:
    p = ROOT / rel_path
    if not p.is_file():
        return None
    try:
        return json.loads(p.read_text(encoding="utf-8"))
    except json.JSONDecodeError:
        return None


def summarize_diff_pair(rel_path: str, old_obj: Any, new_obj: Any, limit: int) -> list[str]:
    lines: list[str] = []
    if old_obj is None and new_obj is not None:
        lines.append("  status: ADDED")
        lines.extend(summarize_json_obj(new_obj, limit))
        return lines
    if old_obj is not None and new_obj is None:
        lines.append("  status: DELETED")
        lines.extend(summarize_json_obj(old_obj, limit))
        return lines

    old_col, old_map = extract_id_map(old_obj)
    new_col, new_map = extract_id_map(new_obj)
    if old_map or new_map:
        old_ids = set(old_map.keys())
        new_ids = set(new_map.keys())
        added = sorted(new_ids - old_ids)
        removed = sorted(old_ids - new_ids)
        modified = sorted(k for k in (old_ids & new_ids) if old_map[k] != new_map[k])
        col_label = new_col or old_col or "items"
        lines.append(
            f"  {col_label}: {len(old_ids)} -> {len(new_ids)} "
            f"(+{len(added)} / -{len(removed)} / ~{len(modified)})"
        )
        for tag, arr in (("added", added), ("removed", removed), ("modified", modified)):
            if arr:
                shown = arr[:limit]
                tail = f" ... (+{len(arr) - limit})" if len(arr) > limit else ""
                lines.append(f"  {tag}: {', '.join(shown)}{tail}")
        return lines

    if isinstance(old_obj, dict) and isinstance(new_obj, dict):
        all_keys = sorted(set(old_obj.keys()) | set(new_obj.keys()))
        changed = [k for k in all_keys if old_obj.get(k) != new_obj.get(k)]
        lines.append(f"  changed top-level keys ({len(changed)}/{len(all_keys)}): {', '.join(changed[:limit])}")
        for k in changed[:10]:
            ov, nv = old_obj.get(k), new_obj.get(k)
            if isinstance(ov, (list, dict)) or isinstance(nv, (list, dict)):
                olen = len(ov) if isinstance(ov, (list, dict)) else "-"
                nlen = len(nv) if isinstance(nv, (list, dict)) else "-"
                lines.append(f"    {k}: len {olen} -> {nlen}")
            else:
                lines.append(f"    {k}: {ov!r} -> {nv!r}")
    elif isinstance(old_obj, list) and isinstance(new_obj, list):
        lines.append(f"  list len: {len(old_obj)} -> {len(new_obj)}")
    else:
        lines.append("  changed scalar/type")
    return lines


def inspect_git_diff(rev_range: str | None, limit: int) -> None:
    if rev_range:
        if ".." in rev_range:
            base_rev, target_rev = rev_range.split("..", 1)
            base_rev = base_rev or "HEAD"
            target_rev = target_rev or "HEAD"
            diff_args = ["diff", "--name-status", base_rev, target_rev, "--", "*.json"]
        else:
            base_rev, target_rev = rev_range, None
            diff_args = ["diff", "--name-status", base_rev, "--", "*.json"]
    else:
        base_rev, target_rev = "HEAD", None
        diff_args = ["diff", "--name-status", "HEAD", "--", "*.json"]

    raw_list = run_git(diff_args).splitlines()
    # 未跟踪的 JSON 文件仅在无显式 rev_range 时补充统计
    untracked: list[str] = []
    if not rev_range:
        untracked = [
            p for p in run_git(["ls-files", "--others", "--exclude-standard", "--", "*.json"]).splitlines()
            if p.strip()
        ]

    if not raw_list and not untracked:
        print("无变更的 JSON 文件。")
        return

    for row in raw_list:
        parts = row.split("\t")
        status = parts[0]
        rel_path = parts[-1]
        old_path = parts[1] if status.startswith("R") and len(parts) >= 3 else rel_path
        old_obj = None if status == "A" else load_git_json(base_rev, old_path)
        new_obj = None if status == "D" else (load_git_json(target_rev, rel_path) if target_rev else load_disk_json(rel_path))
        print(f"[DIFF {status}] {rel_path}")
        for line in summarize_diff_pair(rel_path, old_obj, new_obj, limit):
            print(line)

    for rel_path in untracked:
        new_obj = load_disk_json(rel_path)
        print(f"[UNTRACKED] {rel_path}")
        if new_obj is not None:
            for line in summarize_json_obj(new_obj, limit):
                print(line)


def lookup_id_in_sources(target_id: str, file_path: str | None) -> int:
    search_files: list[Path] = []
    if file_path:
        p = Path(file_path)
        search_files.append(p if p.is_absolute() else ROOT / p)
    else:
        for base in (
            ROOT / "configs/unidic-nlp/constructions/source",
            ROOT / "configs/unidic-nlp/morphology/source",
        ):
            if base.is_dir():
                search_files.extend(sorted(base.rglob("*.json")))

    hits = 0
    for p in search_files:
        if not p.is_file():
            continue
        try:
            data = json.loads(p.read_text(encoding="utf-8"))
        except Exception:
            continue
        col_name, id_map = extract_id_map(data)
        if not id_map:
            continue
        matched_keys = [k for k in id_map if k == target_id or target_id in k]
        if not matched_keys:
            continue
        rel = p.relative_to(ROOT) if p.is_relative_to(ROOT) else p
        for k in matched_keys[:10]:
            hits += 1
            print(f"[MATCH] {rel} ({col_name}) -> {k}")
            print(json.dumps(id_map[k], ensure_ascii=False, indent=2))
        if len(matched_keys) > 10:
            print(f"  ... ({len(matched_keys) - 10} more matches in {rel})")

    if hits == 0:
        print(f"未找到匹配的 ID: {target_id}")
        return 1
    return 0


def main() -> int:
    parser = argparse.ArgumentParser(description="JSON 结构与 Git Diff 摘要工具")
    parser.add_argument("--file", help="查看单个 JSON 文件摘要")
    parser.add_argument("--id", dest="target_id", help="按规则/词条/算子 ID（精确或子串）检索并打印详情")
    parser.add_argument("--git-diff", nargs="?", const="", default=None, help="汇总变更 JSON 的增量与 ID")
    parser.add_argument("--limit", type=int, default=30, help="最多显示的 ID 条数（默认 30）")
    args = parser.parse_args()

    if args.target_id:
        return lookup_id_in_sources(args.target_id, args.file)
    if args.file:
        inspect_file(args.file, args.limit)
        return 0
    if args.git_diff is not None:
        inspect_git_diff(args.git_diff or None, args.limit)
        return 0

    parser.print_help()
    return 1


if __name__ == "__main__":
    sys.exit(main())
