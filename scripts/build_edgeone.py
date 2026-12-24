"""重新生成 EdgeOne 所需的指南、书库资源并构建静态站点。"""

import argparse
import hashlib
import json
import os
import sqlite3
import subprocess
import sys
import zipfile
from pathlib import Path

from cargo_target import resolve_cargo_target_dir

ROOT = Path(__file__).resolve().parents[1]
TARGET_DIR = resolve_cargo_target_dir(ROOT)
DEFAULT_LIBRARY = Path(os.environ.get("READUX_LIBRARY_DIR") or (Path.home() / "Documents/ReadUX Library"))
SERVICE = TARGET_DIR / ("release/readux-nlp.exe" if sys.platform == "win32" else "release/readux-nlp")


def run(label, command):
    print(f"\n== {label} ==", flush=True)
    subprocess.run(command, cwd=ROOT, check=True)


def digest_file(digest, path):
    path = Path(path)
    digest.update(path.name.encode("utf-8"))
    with path.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(chunk)


def resolve_knowledge_pack_path():
    env_pack = (os.environ.get("READUX_KNOWLEDGE_PACK") or "").strip()
    if env_pack:
        path = Path(env_pack)
        if not path.is_file():
            raise FileNotFoundError(f"环境变量 READUX_KNOWLEDGE_PACK 指向的文件不存在：{path}")
        return path
    return ROOT / "packs/free.rkpack"


def book_version(book_id, row, resources, library=DEFAULT_LIBRARY, pack_path=None):
    digest = hashlib.sha256()
    digest_file(digest, pack_path or resolve_knowledge_pack_path())
    digest_file(digest, SERVICE)
    digest_file(digest, ROOT / "scripts/generate_static_library.py")
    content = library / "books" / book_id / "content.md"
    digest_file(digest, content)
    digest.update(json.dumps(row, ensure_ascii=False, sort_keys=True, default=str).encode("utf-8"))
    for resource in resources:
        path = library / resource["relative_path"]
        digest_file(digest, path)
    return "edge-" + digest.hexdigest()[:16]


def build_books(library=DEFAULT_LIBRARY, pack_path=None):
    database = library / "library.sqlite"
    if not database.is_file():
        raise FileNotFoundError(f"本机书库不存在：{database}")
    catalog_path = ROOT / "public/library/catalog.json"
    catalog = json.loads(catalog_path.read_text(encoding="utf-8"))
    published = {item["id"] for item in catalog.get("books", [])}
    if not published:
        raise ValueError("public/library/catalog.json 没有已发布书籍")
    source = sqlite3.connect(f"file:{database.resolve().as_posix()}?mode=ro", uri=True)
    source.row_factory = sqlite3.Row
    books = source.execute("SELECT * FROM books ORDER BY title, id").fetchall()
    books = [book for book in books if book["id"] in published]
    if not books:
        raise ValueError("已发布目录中的书籍在本机书库中均不存在")
    for record in books:
        book = dict(record)
        resources = [dict(item) for item in source.execute(
            "SELECT * FROM resources WHERE book_id=? ORDER BY position", (book["id"],))]
        version = book_version(book["id"], book, resources, library=library, pack_path=pack_path)
        print(f"书籍资源：{book['title']} [{book['id']}]", flush=True)
        run("静态书库", [sys.executable, "-X", "utf8", "scripts/generate_static_library.py",
                          "--book-id", book["id"], "--library", str(library),
                          "--service", str(SERVICE), "--version", version,
                          "--work-dir", str(ROOT / "data/edgeone-cache")])
    source.close()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--library", type=Path, default=DEFAULT_LIBRARY, help="书库目录（默认读取 READUX_LIBRARY_DIR 或 ~/Documents/ReadUX Library）")
    parser.add_argument("--knowledge-pack", type=Path, default=None, help="语言知识包路径（默认读取 READUX_KNOWLEDGE_PACK 或 packs/free.rkpack）")
    parser.add_argument("--skip-service-build", action="store_true", help="跳过 Cargo release 编译，直接复用现有 readux-nlp.exe")
    parser.add_argument("--skip-guides", action="store_true", help="跳过指南快照重生成")
    args = parser.parse_args()

    pack_path = args.knowledge_pack.resolve() if args.knowledge_pack else resolve_knowledge_pack_path()
    if not pack_path.is_file():
        raise FileNotFoundError(f"知识包不存在：{pack_path}")
    os.environ["READUX_KNOWLEDGE_PACK"] = str(pack_path)

    if not args.skip_service_build:
        run("正式分析服务", ["cargo", "build", "--release", "-p", "readux-cli", "--bin", "readux-nlp"])
    if not SERVICE.is_file():
        raise FileNotFoundError(f"分析服务构建产物不存在：{SERVICE}")

    if not args.skip_guides:
        for lesson in ("1.1", "2.1", "stage11"):
            run(f"指南快照 {lesson}", [sys.executable, "-X", "utf8", "scripts/generate_grammar_guide_analysis.py",
                                       "--lesson", lesson, "--service", str(SERVICE)])

    print("\nEdgeOne 发布书目将以 public/library/catalog.json 为准。", flush=True)
    build_books(library=args.library.resolve(), pack_path=pack_path)
    npm_cmd = "npm.cmd" if sys.platform == "win32" else "npm"
    run("EdgeOne 静态构建", [npm_cmd, "run", "build"])
    archive = ROOT / "dist.zip"
    with zipfile.ZipFile(archive, "w", compression=zipfile.ZIP_DEFLATED, compresslevel=9) as output:
        for path in sorted((ROOT / "dist").rglob("*")):
            if path.is_file():
                output.write(path, path.relative_to(ROOT / "dist").as_posix())
    print(f"EdgeOne ZIP 已生成：{archive} ({archive.stat().st_size} bytes)", flush=True)
    print("\nEdgeOne 资源和 dist 构建已完成。", flush=True)


if __name__ == "__main__":
    main()
