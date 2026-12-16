"""解析工作区共享 Cargo target 目录（优先使用 CARGO_TARGET_DIR，否则回退主工作区 target）。"""
from __future__ import annotations

import os
from pathlib import Path
import subprocess


def resolve_cargo_target_dir(repo_root: Path) -> Path:
    env_dir = (os.environ.get("CARGO_TARGET_DIR") or "").strip()
    if env_dir:
        return Path(env_dir).expanduser().resolve()
    try:
        proc = subprocess.run(
            ["git", "-C", str(repo_root), "rev-parse", "--git-common-dir"],
            capture_output=True,
            text=True,
            encoding="utf-8",
            check=True,
        )
        common_raw = proc.stdout.strip()
        if common_raw:
            common_dir = Path(common_raw)
            if not common_dir.is_absolute():
                common_dir = (repo_root / common_dir).resolve()
            else:
                common_dir = common_dir.resolve()
            main_root = common_dir.parent
            if main_root.is_dir():
                return main_root / "target"
    except Exception:
        pass
    return repo_root / "target"
