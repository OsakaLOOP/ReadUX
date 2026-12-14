"""工作台更新单个条目的消歧分档，沿用构式目录编译器的校验和输出。"""
import sys
from build_construction_catalog import SOURCE_DIR, format_json, main, read_json


def update(category, tier):
    path = SOURCE_DIR / "disambiguation.json"
    policy = read_json(path)
    levels = ("deterministic", "fast_local", "deep_reasoning")
    old = next((k for k in levels if category in policy[k]), None)
    if old is None or tier not in levels:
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
