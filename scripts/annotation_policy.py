"""工作台更新单个条目的消歧分档，沿用构式目录编译器的校验和输出。"""
import sys
from build_construction_catalog import SOURCE_DIR, format_json, main, read_json


def update(category, tier):
    levels = ("deterministic", "static_parallel", "fast_local", "deep_reasoning")
    if tier not in levels:
        raise ValueError("分档无效")
    bundle_path = SOURCE_DIR / "bundles" / f"{category}.json"
    if bundle_path.is_file():
        bd = read_json(bundle_path)
        dis = bd.get("disambiguation")
        if not isinstance(dis, dict) or dis.get("default_tier") not in levels:
            raise ValueError("Entry Bundle 消歧配置无效")
        if dis["default_tier"] != tier:
            original = bundle_path.read_text(encoding="utf-8")
            dis["default_tier"] = tier
            bundle_path.write_text(format_json(bd), encoding="utf-8", newline="\n")
            return bundle_path, original
        return None
    path = SOURCE_DIR / "disambiguation.json"
    policy = read_json(path)
    old = next((k for k in levels if category in policy[k]), None)
    if old is None:
        raise ValueError("条目或分档无效")
    if old != tier:
        original = path.read_text(encoding="utf-8")
        policy[old].remove(category)
        policy[tier].append(category)
        path.write_text(format_json(policy), encoding="utf-8", newline="\n")
        return path, original


if __name__ == "__main__":
    previous = None
    if len(sys.argv) == 3:
        previous = update(*sys.argv[1:])
        del sys.argv[1:]
    result = 1
    try:
        result = main()
    finally:
        if result and previous:
            previous[0].write_text(previous[1], encoding="utf-8", newline="\n")
    raise SystemExit(result)
