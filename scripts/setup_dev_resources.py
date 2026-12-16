"""准备 ReadUX 本地开发、CI 与多 worktree 共享的大文件资源与可选 GiNZA 环境。"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
from urllib.error import HTTPError, URLError
from urllib.request import Request, urlopen
import zipfile

ROOT = Path(__file__).resolve().parents[1]
MANIFEST_PATH = ROOT / "configs" / "dev-resources-manifest.json"
GINZA_DIR = ROOT / "experiments" / "ginza311"
GINZA_PACKAGES = [
    "ginza==5.2.1",
    "ja-ginza==5.2.0",
    "sudachidict_core==20260723",
]

PROFILE_PACKS = {
    "minimal": ("unidic",),
    "dev": ("unidic", "dicts", "guides"),
    "ci-frontend": ("guides",),
    "ci-rust": ("unidic", "baselines"),
    "release": ("dicts", "guides"),
    "full": ("unidic", "dicts", "guides", "baselines"),
}


def load_manifest() -> dict:
    return json.loads(MANIFEST_PATH.read_text(encoding="utf-8"))


def default_cache_dir() -> Path:
    if env_cache := os.environ.get("READUX_RESOURCE_CACHE"):
        return Path(env_cache).expanduser()
    if sys.platform == "win32":
        base = Path(os.environ.get("LOCALAPPDATA") or (Path.home() / "AppData" / "Local"))
        return base / "ReadUX" / "resource-cache"
    if sys.platform == "darwin":
        return Path.home() / "Library" / "Caches" / "ReadUX" / "resource-cache"
    xdg = Path(os.environ.get("XDG_CACHE_HOME") or (Path.home() / ".cache"))
    return xdg / "readux" / "resource-cache"


def discover_main_worktree(repo_root: Path) -> Path | None:
    """若当前处于二级 git worktree，解析主工作区根目录以复用本地已有大文件。"""
    dot_git = repo_root / ".git"
    if not dot_git.is_file():
        return None
    try:
        proc = subprocess.run(
            ["git", "-C", str(repo_root), "rev-parse", "--git-common-dir"],
            capture_output=True,
            text=True,
            encoding="utf-8",
            check=True,
        )
        common_raw = proc.stdout.strip()
        if not common_raw:
            return None
        common_dir = Path(common_raw)
        if not common_dir.is_absolute():
            common_dir = (repo_root / common_dir).resolve()
        else:
            common_dir = common_dir.resolve()
        candidate = common_dir.parent
        if candidate != repo_root.resolve() and candidate.is_dir():
            return candidate
    except Exception:
        return None
    return None


def link_or_copy(src: Path, dst: Path) -> str:
    """优先使用硬链接零磁盘占用分发；跨盘符或文件系统不支持时回退复制。"""
    dst.parent.mkdir(parents=True, exist_ok=True)
    if dst.exists() or dst.is_symlink():
        dst.unlink()
    try:
        os.link(src, dst)
        return "hardlink"
    except OSError:
        shutil.copy2(src, dst)
        return "copy"


def file_sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        for chunk in iter(lambda: stream.read(8 * 1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest().lower()


def download_release_asset(
    repo: str, tag: str, asset_name: str, destination: Path, expected_sha256: str | None
) -> None:
    url = f"https://github.com/{repo}/releases/download/{tag}/{asset_name}"
    headers = {"User-Agent": "readux-dev-setup"}
    token = os.environ.get("GH_TOKEN") or os.environ.get("GITHUB_TOKEN")
    if token:
        headers["Authorization"] = f"Bearer {token}"

    tmp_part = destination.with_suffix(destination.suffix + ".part")
    tmp_part.parent.mkdir(parents=True, exist_ok=True)

    downloaded = False
    try:
        req = Request(url, headers=headers)
        with urlopen(req, timeout=120) as resp, tmp_part.open("wb") as out:
            while chunk := resp.read(8 * 1024 * 1024):
                out.write(chunk)
        downloaded = True
    except (HTTPError, URLError, OSError) as err:
        tmp_part.unlink(missing_ok=True)
        gh = shutil.which("gh")
        if not gh:
            raise RuntimeError(
                f"无法直连下载 {url} ({err})，且未检测到 gh CLI；"
                "请检查网络、设置 GH_TOKEN，或安装并登录 `gh auth login`。"
            ) from err
        cmd = [
            gh,
            "release",
            "download",
            tag,
            "--repo",
            repo,
            "--pattern",
            asset_name,
            "--output",
            str(tmp_part),
        ]
        res = subprocess.run(cmd, cwd=ROOT)
        if res.returncode != 0:
            tmp_part.unlink(missing_ok=True)
            raise RuntimeError(f"通过 gh 拉取 {asset_name} 失败。") from err
        downloaded = True

    if downloaded and expected_sha256:
        actual = file_sha256(tmp_part)
        if actual != expected_sha256.lower():
            tmp_part.unlink(missing_ok=True)
            raise RuntimeError(f"{asset_name} SHA-256 校验失败：期望 {expected_sha256}，实际 {actual}")

    tmp_part.replace(destination)


def extract_pack_to_cache(zip_path: Path, pack: dict, cache_files_root: Path) -> None:
    files_map: dict[str, str] = pack.get("files", {})
    with zipfile.ZipFile(zip_path) as archive:
        names = set(archive.namelist())
        for member, rel_target in files_map.items():
            if member not in names:
                raise RuntimeError(f"压缩包 {zip_path.name} 中缺少 {member}")
            cache_target = cache_files_root / rel_target
            cache_target.parent.mkdir(parents=True, exist_ok=True)
            tmp_out = cache_target.with_suffix(cache_target.suffix + ".tmp")
            with archive.open(member) as src, tmp_out.open("wb") as dst:
                shutil.copyfileobj(src, dst)
            tmp_out.replace(cache_target)


def seed_cache_from_local(
    pack: dict,
    repo_root: Path,
    main_worktree: Path | None,
    cache_files_root: Path,
    force: bool,
) -> bool:
    """尝试从当前工作区或主工作区向共享缓存补齐资源（零网络开销）。"""
    if force:
        return False
    files_map: dict[str, str] = pack.get("files", {})
    aliases: dict[str, str] = pack.get("aliases", {})

    search_roots = [repo_root]
    if main_worktree is not None:
        search_roots.append(main_worktree)

    all_ready = True
    for member, rel_target in files_map.items():
        cache_target = cache_files_root / rel_target
        if cache_target.is_file():
            continue
        candidate_rels = [rel_target]
        if member in aliases:
            candidate_rels.append(aliases[member])
        found: Path | None = None
        for base in search_roots:
            for rel in candidate_rels:
                p = base / rel
                if p.is_file():
                    found = p
                    break
            if found is not None:
                break
        if found is None:
            all_ready = False
            continue
        link_or_copy(found, cache_target)
    return all_ready


def ensure_pack(
    pack_name: str,
    pack: dict,
    *,
    repo: str,
    tag: str,
    repo_root: Path,
    main_worktree: Path | None,
    cache_dir: Path,
    local_zip: Path | None,
    force: bool,
    link_only: bool,
    quiet: bool,
) -> tuple[int, int]:
    """确保指定资源包的文件已就绪到当前工作区。返回 (linked_count, missing_count)。"""
    cache_files_root = cache_dir / "files"
    files_map: dict[str, str] = pack.get("files", {})
    aliases: dict[str, str] = pack.get("aliases", {})

    if not force:
        seed_cache_from_local(pack, repo_root, main_worktree, cache_files_root, force=False)

    cache_complete = all((cache_files_root / rel).is_file() for rel in files_map.values())

    if (not cache_complete or force) and not link_only:
        if pack_name == "unidic" and local_zip is not None:
            if not local_zip.is_file():
                raise RuntimeError(f"指定的本地压缩包不存在：{local_zip}")
            extract_pack_to_cache(local_zip, pack, cache_files_root)
        else:
            with tempfile.TemporaryDirectory(prefix=f"readux-{pack_name}-") as tmp:
                zip_path = Path(tmp) / pack["asset"]
                if not quiet:
                    print(f"正在拉取 {pack['asset']} ({repo}@{tag}) ...")
                download_release_asset(repo, tag, pack["asset"], zip_path, pack.get("sha256"))
                extract_pack_to_cache(zip_path, pack, cache_files_root)
        cache_complete = True

    linked = 0
    missing = 0
    for member, rel_target in files_map.items():
        targets = [repo_root / rel_target]
        if member in aliases:
            targets.append(repo_root / aliases[member])
        # 若主工作区与当前 worktree 处于同一文件系统，优先直接硬链接主工作区文件（零拷贝、跨盘符不复制）。
        local_src: Path | None = None
        if not force and main_worktree is not None:
            candidate_rels = [rel_target]
            if member in aliases:
                candidate_rels.append(aliases[member])
            for rel in candidate_rels:
                p = main_worktree / rel
                if p.is_file():
                    local_src = p
                    break
        cache_src = cache_files_root / rel_target
        src = local_src if local_src is not None else (cache_src if cache_src.is_file() else None)
        if src is None:
            missing += 1
            continue
        for dst in targets:
            if force or not dst.is_file():
                mode = link_or_copy(src, dst)
                linked += 1
                if not quiet:
                    print(f"已就绪 ({mode}) {dst.relative_to(repo_root)}")
    return linked, missing


def venv_python(venv_dir: Path) -> Path:
    if sys.platform == "win32":
        return venv_dir / "Scripts" / "python.exe"
    return venv_dir / "bin" / "python"


def _is_reparse_or_symlink(path: Path) -> bool:
    if path.is_symlink():
        return True
    if sys.platform == "win32" and path.exists():
        try:
            import ctypes
            FILE_ATTRIBUTE_REPARSE_POINT = 0x0400
            attrs = ctypes.windll.kernel32.GetFileAttributesW(str(path))
            return attrs != -1 and bool(attrs & FILE_ATTRIBUTE_REPARSE_POINT)
        except Exception:
            return False
    return False


def ensure_shared_cargo_target(
    repo_root: Path, main_worktree: Path | None, *, quiet: bool
) -> None:
    """在二级 worktree 中将 `target/` 链接至主工作区共享目录，避免多份 Gigabytes 重复产物。"""
    if main_worktree is None or os.environ.get("CARGO_TARGET_DIR"):
        return
    shared_target = main_worktree / "target"
    shared_target.mkdir(parents=True, exist_ok=True)
    local_target = repo_root / "target"
    if _is_reparse_or_symlink(local_target):
        return
    if local_target.exists():
        # 若 worktree 本地仅残留空目录则直接替换；非空目录提示清理而不擅自删除。
        if local_target.is_dir() and not any(local_target.iterdir()):
            local_target.rmdir()
        else:
            if not quiet:
                print(
                    f"[提示] 当前 worktree 存在独立 target 目录：{local_target}；"
                    f"建议清理后执行 `npm run setup:worktree` 以共享 {shared_target}。"
                )
            return
    if sys.platform == "win32":
        subprocess.run(
            ["cmd", "/c", "mklink", "/J", str(local_target), str(shared_target)],
            check=True,
            stdout=subprocess.DEVNULL if quiet else None,
        )
    else:
        os.symlink(shared_target, local_target, target_is_directory=True)
    if not quiet:
        print(f"已链接共享 Cargo target：{local_target} -> {shared_target}")


def prepare_ginza(main_worktree: Path | None) -> None:
    py = venv_python(GINZA_DIR)
    if py.exists():
        print(f"GiNZA 环境已就绪：{GINZA_DIR.relative_to(ROOT)}")
        return
    if main_worktree is not None:
        main_py = venv_python(main_worktree / "experiments" / "ginza311")
        if main_py.exists():
            print(f"检测到主工作区已有 GiNZA 环境，Rust 开发配置将自动复用：{main_py}")
            return
    print(f"正在创建 GiNZA 虚拟环境：{GINZA_DIR.relative_to(ROOT)} ...")
    subprocess.run([sys.executable, "-m", "venv", str(GINZA_DIR)], check=True)
    print(f"正在安装 GiNZA 依赖：{', '.join(GINZA_PACKAGES)} ...")
    subprocess.run([str(py), "-m", "pip", "install", "--upgrade", "pip"], check=True)
    subprocess.run([str(py), "-m", "pip", "install", *GINZA_PACKAGES], check=True)


def print_summary(cache_dir: Path) -> None:
    print("\n--- 本地开发资源检查 ---")
    checks = [
        ("共享资源缓存", cache_dir),
        ("UniDic CWJ", ROOT / "experiments" / "unidic-source" / "unidic-cwj-202512.vibrato.dic"),
        ("UniDic CSJ", ROOT / "experiments" / "unidic-source" / "unidic-csj-202512.vibrato.dic"),
        ("词典源包 (starter)", ROOT / "data" / "dict-sources" / "starter.kdict"),
        ("词典源包 (daijirin)", ROOT / "data" / "dict-sources" / "daijirin.kdict"),
        ("词典源包 (shogakukan)", ROOT / "data" / "dict-sources" / "shogakukan.kdict"),
        ("词典源包 (crown)", ROOT / "data" / "dict-sources" / "crown.kdict"),
        ("语法指南快照 (stage11)", ROOT / "src" / "grammar-guide" / "lesson-stage11-analysis.json"),
        ("活用运行配置", ROOT / "configs" / "unidic-nlp" / "morphology.json"),
        ("GiNZA Python", venv_python(GINZA_DIR)),
    ]
    for label, path in checks:
        status = "就绪" if path.exists() else "缺失"
        display = str(path) if not path.is_relative_to(ROOT) else str(path.relative_to(ROOT))
        print(f"  [{status}] {label}: {display}")


def main() -> int:
    manifest = load_manifest()
    parser = argparse.ArgumentParser(description="准备 ReadUX 本地开发、CI 与多 worktree 共享资源")
    parser.add_argument("--repo", default=manifest["default_repo"], help="GitHub 仓库 (owner/name)")
    parser.add_argument("--tag", default=manifest["default_tag"], help="Release 标签")
    parser.add_argument(
        "--profile",
        choices=tuple(PROFILE_PACKS.keys()),
        default="dev",
        help="资源组合预设（默认 dev：unidic + dicts + guides）",
    )
    parser.add_argument("--packs", default=None, help="显式指定逗号分隔的资源包名，覆盖 --profile")
    parser.add_argument("--cache-dir", type=Path, default=None, help="覆写本机共享缓存目录")
    parser.add_argument("--zip", type=Path, default=None, help="本地 unidic-vibrato-2512.zip 路径")
    parser.add_argument("--skip-unidic", action="store_true", help="跳过 UniDic 词典准备")
    parser.add_argument("--with-ginza", action="store_true", help="安装 GiNZA Python 虚拟环境")
    parser.add_argument("--link-only", action="store_true", help="仅从本机缓存或主 worktree 硬链接，不联网")
    parser.add_argument("--force", action="store_true", help="强制重新拉取并覆盖已有资源")
    parser.add_argument("--quiet", action="store_true", help="精简输出（适合 git hook 调用）")
    args = parser.parse_args()

    cache_dir = (args.cache_dir or default_cache_dir()).resolve()
    main_worktree = discover_main_worktree(ROOT)

    selected = (
        [p.strip() for p in args.packs.split(",") if p.strip()]
        if args.packs
        else list(PROFILE_PACKS[args.profile])
    )
    if args.skip_unidic:
        selected = [p for p in selected if p != "unidic"]

    packs_cfg: dict[str, dict] = manifest["packs"]
    unknown = [p for p in selected if p not in packs_cfg]
    if unknown:
        raise RuntimeError(f"未知资源包：{', '.join(unknown)}（可选：{', '.join(packs_cfg)}）")

    total_linked = 0
    total_missing = 0
    for pack_name in selected:
        linked, missing = ensure_pack(
            pack_name,
            packs_cfg[pack_name],
            repo=args.repo,
            tag=args.tag,
            repo_root=ROOT,
            main_worktree=main_worktree,
            cache_dir=cache_dir,
            local_zip=args.zip,
            force=args.force,
            link_only=args.link_only,
            quiet=args.quiet,
        )
        total_linked += linked
        total_missing += missing

    if args.with_ginza and not args.link_only:
        prepare_ginza(main_worktree)

    if args.profile in ("dev", "full") or args.link_only:
        ensure_shared_cargo_target(ROOT, main_worktree, quiet=args.quiet)

    if args.link_only:
        if not args.quiet and total_linked:
            print(f"已从共享缓存同步 {total_linked} 个资源文件。")
        if not args.quiet and total_missing:
            print(f"[提示] 仍有 {total_missing} 个大文件未在本机缓存就绪，可按需执行 `npm run setup:dev`。")
        return 0

    if not args.quiet:
        print_summary(cache_dir)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
