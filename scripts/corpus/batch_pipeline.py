"""统一语料准备、Colab 单元导出与冻结结果导入编排脚本。"""
from __future__ import annotations

import argparse
import json
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
from cargo_target import resolve_cargo_target_dir  # noqa: E402

TARGET_DIR = resolve_cargo_target_dir(ROOT)


def resolve_service_binary(requested: Path) -> Path:
    candidates = [
        requested,
        TARGET_DIR / "release/readux-nlp.exe",
        TARGET_DIR / "debug/readux-nlp.exe",
    ]
    existing = [p.resolve() for p in candidates if p.is_file()]
    if not existing:
        raise FileNotFoundError(
            "未找到 readux-nlp 可执行文件（请先运行 cargo build --release -p readux-cli --bin readux-nlp）"
        )
    # 优先选择支持 frozen-status 子命令且修改时间最新的二进制，避免调用旧版 release 产物
    compatible = []
    for path in existing:
        probe = subprocess.run([str(path), "frozen-status"], cwd=ROOT, capture_output=True, text=True, encoding="utf-8")
        if probe.returncode == 0 and probe.stdout.strip().startswith("{"):
            compatible.append((path.stat().st_mtime, path))
    if not compatible:
        raise RuntimeError(
            "找到的 readux-nlp.exe 版本过旧（不支持 frozen-status / prepare-units），请重新编译：cargo build --release -p readux-cli --bin readux-nlp"
        )
    compatible.sort(reverse=True)
    return compatible[0][1]


def run_cli(binary: Path, args: list[str]) -> dict:
    cmd = [str(binary), *args]
    proc = subprocess.run(cmd, cwd=ROOT, encoding="utf-8", capture_output=True)
    if proc.returncode != 0:
        raise RuntimeError(f"命令失败 {' '.join(cmd)}:\n{proc.stderr}\n{proc.stdout}")
    out = proc.stdout.strip()
    if not out:
        raise RuntimeError(f"命令未返回有效 JSON 输出 {' '.join(cmd)}:\n{proc.stderr}")
    return json.loads(out)


def prepare_colab(args):
    binary = resolve_service_binary(args.service)
    imported_books = []

    if args.aozora_manifest and args.aozora_manifest.is_file():
        data = json.loads(args.aozora_manifest.read_text(encoding="utf-8"))
        for book in data.get("books", []):
            md_path = Path(book["markdown_path"])
            if not md_path.is_file():
                continue
            res = run_cli(
                binary,
                [
                    "import-book",
                    str(md_path),
                    "--library",
                    str(args.library),
                    "--title",
                    book["title"],
                    "--author",
                    book.get("author", ""),
                    "--tag",
                    "青空文庫",
                ],
            )
            imported_books.append(res)

    if args.bangumi_queue and args.bangumi_queue.is_file():
        data = json.loads(args.bangumi_queue.read_text(encoding="utf-8"))
        for subj in data.get("subjects", []):
            candidates = []
            if subj.get("epub_path"):
                candidates.append(subj["epub_path"])
            for vol in subj.get("volumes") or []:
                if vol.get("epub_path"):
                    candidates.append(vol["epub_path"])
            for epub in candidates:
                if not Path(epub).is_file():
                    continue
                cli_args = [
                    "import-book",
                    str(epub),
                    "--library",
                    str(args.library),
                    "--tag",
                    "Bangumi",
                ]
                for t in (subj.get("tags") or [])[:3]:
                    cli_args.extend(["--tag", t])
                res = run_cli(binary, cli_args)
                imported_books.append(res)

    if args.extra_dir and args.extra_dir.is_dir():
        for ext in ("*.epub", "*.md"):
            for path in sorted(args.extra_dir.rglob(ext)):
                res = run_cli(binary, ["import-book", str(path), "--library", str(args.library)])
                imported_books.append(res)

    prep_args = [
        "prepare-units",
        "--output",
        str(args.units_output),
        "--library",
        str(args.library),
        "--all",
    ]
    if args.freeze_unidic:
        prep_args.append("--freeze-unidic")
    if args.skip_existing_external:
        prep_args.append("--skip-existing-external")
    prep_summary = run_cli(binary, prep_args)
    print(
        json.dumps(
            {
                "imported_count": len(imported_books),
                "prepare_summary": prep_summary,
            },
            ensure_ascii=False,
            indent=2,
        ),
        flush=True,
    )


def ingest_colab(args):
    binary = resolve_service_binary(args.service)
    import_args = ["import-frozen", str(args.bundle)]
    if args.pack_name:
        import_args.extend(["--pack-name", args.pack_name])
    if args.origin:
        import_args.extend(["--origin", args.origin])
    import_report = run_cli(binary, import_args)
    result = {"import_report": import_report}

    if args.verify_book_id:
        analyze_args = [
            "analyze-book",
            "--book-id",
            args.verify_book_id,
            "--library",
            str(args.library),
            "--frozen-only",
        ]
        result["verify_analysis"] = run_cli(binary, analyze_args)

    print(json.dumps(result, ensure_ascii=False, indent=2), flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="cmd", required=True)

    p_prep = sub.add_parser("prepare-colab", help="导入书籍、冻结 UniDic 并导出 Colab 单元包")
    p_prep.add_argument("--service", type=Path, default=TARGET_DIR / "release/readux-nlp.exe")
    p_prep.add_argument("--library", type=Path, default=Path.home() / "Documents/ReadUX Library")
    p_prep.add_argument("--aozora-manifest", type=Path, default=ROOT / "data/corpus/aozora/aozora_manifest.json")
    p_prep.add_argument("--bangumi-queue", type=Path, default=ROOT / "data/corpus/bangumi_queue.json")
    p_prep.add_argument("--extra-dir", type=Path, help="附加本地 EPUB/Markdown 目录")
    p_prep.add_argument("--units-output", type=Path, default=ROOT / "data/corpus/colab_units.jsonl.gz")
    p_prep.add_argument("--freeze-unidic", action="store_true", default=True)
    p_prep.add_argument("--no-freeze-unidic", action="store_false", dest="freeze_unidic")
    p_prep.add_argument("--skip-existing-external", action="store_true", default=True)

    p_ing = sub.add_parser("ingest-colab", help="导入 Colab 冻结产物并验证纯应用内分析")
    p_ing.add_argument("--service", type=Path, default=TARGET_DIR / "release/readux-nlp.exe")
    p_ing.add_argument("--library", type=Path, default=Path.home() / "Documents/ReadUX Library")
    p_ing.add_argument("--bundle", type=Path, required=True)
    p_ing.add_argument("--pack-name", default=None)
    p_ing.add_argument("--origin", default="colab-gpu")
    p_ing.add_argument("--verify-book-id", default=None)

    args = parser.parse_args()
    if args.cmd == "prepare-colab":
        prepare_colab(args)
    elif args.cmd == "ingest-colab":
        ingest_colab(args)


if __name__ == "__main__":
    main()
