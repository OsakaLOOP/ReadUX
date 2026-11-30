"""准备本地开发与调试所需的 UniDic 词典与可选 GiNZA Python 环境。"""

from __future__ import annotations

import argparse
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import zipfile

ROOT = Path(__file__).resolve().parent.parent
UNIDIC_DIR = ROOT / "experiments" / "unidic-source"
CWJ_DEST = UNIDIC_DIR / "unidic-cwj-202512.vibrato.dic"
CSJ_DEST = UNIDIC_DIR / "unidic-csj-202512.vibrato.dic"
GINZA_DIR = ROOT / "experiments" / "ginza311"
GINZA_PACKAGES = [
    "ginza==5.2.1",
    "ja-ginza==5.2.0",
    "sudachidict_core==20260723",
]


def venv_python(venv_dir: Path) -> Path:
    if sys.platform == "win32":
        return venv_dir / "Scripts" / "python.exe"
    return venv_dir / "bin" / "python"


def extract_unidic_from_zip(zip_path: Path) -> None:
    UNIDIC_DIR.mkdir(parents=True, exist_ok=True)
    mapping = {
        "nlp/cwj.dic": CWJ_DEST,
        "nlp/csj.dic": CSJ_DEST,
    }
    with zipfile.ZipFile(zip_path) as archive:
        names = set(archive.namelist())
        for member, dest in mapping.items():
            if member not in names:
                raise RuntimeError(f"压缩包 {zip_path} 中缺少 {member}")
            with archive.open(member) as src, dest.open("wb") as dst:
                shutil.copyfileobj(src, dst)
            print(f"已写入 {dest.relative_to(ROOT)}")


def prepare_unidic(repo: str, tag: str, local_zip: Path | None, force: bool) -> None:
    if not force and CWJ_DEST.exists() and CSJ_DEST.exists():
        print("UniDic CWJ/CSJ 词典已就绪，跳过下载。")
        return

    cached_cwj = ROOT / "release-resources" / "nlp" / "cwj.dic"
    cached_csj = ROOT / "release-resources" / "nlp" / "csj.dic"
    if not force and local_zip is None and cached_cwj.exists() and cached_csj.exists():
        UNIDIC_DIR.mkdir(parents=True, exist_ok=True)
        shutil.copy2(cached_cwj, CWJ_DEST)
        shutil.copy2(cached_csj, CSJ_DEST)
        print("已从 release-resources/nlp/ 复制 UniDic CWJ/CSJ 词典。")
        return

    if local_zip is not None:
        if not local_zip.exists():
            raise RuntimeError(f"指定的本地压缩包不存在：{local_zip}")
        extract_unidic_from_zip(local_zip)
        return

    gh = shutil.which("gh")
    if not gh:
        raise RuntimeError(
            "未检测到 GitHub CLI (gh)。请先安装 gh 并执行 `gh auth login`，"
            "或手动下载 unidic-vibrato-2512.zip 后通过 --zip 指定。"
        )

    with tempfile.TemporaryDirectory(prefix="readux-unidic-") as tmp:
        zip_path = Path(tmp) / "unidic-vibrato-2512.zip"
        cmd = [
            gh,
            "release",
            "download",
            tag,
            "--repo",
            repo,
            "--pattern",
            "unidic-vibrato-2512.zip",
            "--output",
            str(zip_path),
        ]
        print(f"正在从 {repo} ({tag}) 拉取 unidic-vibrato-2512.zip ...")
        result = subprocess.run(cmd, cwd=ROOT)
        if result.returncode != 0:
            raise RuntimeError(
                "拉取 unidic-vibrato-2512.zip 失败；若仓库为私有，请确认已执行 `gh auth login`。"
            )
        extract_unidic_from_zip(zip_path)


def prepare_ginza() -> None:
    py = venv_python(GINZA_DIR)
    if not py.exists():
        print(f"正在创建 GiNZA 虚拟环境：{GINZA_DIR.relative_to(ROOT)} ...")
        subprocess.run([sys.executable, "-m", "venv", str(GINZA_DIR)], check=True)
    print(f"正在安装 GiNZA 依赖：{', '.join(GINZA_PACKAGES)} ...")
    subprocess.run([str(py), "-m", "pip", "install", "--upgrade", "pip"], check=True)
    subprocess.run([str(py), "-m", "pip", "install", *GINZA_PACKAGES], check=True)


def print_summary() -> None:
    print("\n--- 本地开发资源检查 ---")
    checks = [
        ("UniDic CWJ", CWJ_DEST),
        ("UniDic CSJ", CSJ_DEST),
        ("活用运行配置", ROOT / "configs" / "unidic-nlp" / "morphology.json"),
        ("词典源包 (starter)", ROOT / "data" / "dict-sources" / "starter.kdict"),
        ("GiNZA Python", venv_python(GINZA_DIR)),
    ]
    for label, path in checks:
        status = "就绪" if path.exists() else "缺失"
        print(f"  [{status}] {label}: {path.relative_to(ROOT)}")


def main() -> int:
    parser = argparse.ArgumentParser(description="准备 ReadUX 本地开发与调试资源")
    parser.add_argument("--repo", default="OsakaLOOP/ReadUX", help="GitHub 仓库 (owner/name)")
    parser.add_argument("--tag", default="resources-v1", help="Release 标签")
    parser.add_argument("--zip", type=Path, default=None, help="本地 unidic-vibrato-2512.zip 路径")
    parser.add_argument("--skip-unidic", action="store_true", help="跳过 UniDic 词典准备")
    parser.add_argument("--with-ginza", action="store_true", help="安装 GiNZA Python 虚拟环境")
    parser.add_argument("--force", action="store_true", help="强制覆盖已有词典文件")
    args = parser.parse_args()

    if not args.skip_unidic:
        prepare_unidic(args.repo, args.tag, args.zip, args.force)
    if args.with_ginza:
        prepare_ginza()
    print_summary()
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
