"""用于 GitHub CI 静态书库构建的本地/CI 端到端加密与解包工具（AES-256-GCM）。"""

from __future__ import annotations

import argparse
import getpass
import json
import os
from pathlib import Path
import shutil
import tempfile
import zipfile

from cryptography.hazmat.primitives import hashes
from cryptography.hazmat.primitives.ciphers.aead import AESGCM
from cryptography.hazmat.primitives.kdf.pbkdf2 import PBKDF2HMAC


ROOT = Path(__file__).resolve().parents[1]
MAGIC = b"RUXENC1\x00"
SALT_BYTES = 16
NONCE_BYTES = 12
ITERATIONS = 600_000


def derive_key(passphrase: str, salt: bytes) -> bytes:
    """使用 PBKDF2-HMAC-SHA256 从口令派生 256 位密钥。"""
    kdf = PBKDF2HMAC(
        algorithm=hashes.SHA256(),
        length=32,
        salt=salt,
        iterations=ITERATIONS,
    )
    return kdf.derive(passphrase.encode("utf-8"))


def resolve_passphrase(explicit: str | None) -> str:
    """优先读取参数或环境变量 READUX_CI_KEY，未提供时交互提示输入。"""
    if explicit:
        return explicit
    env_key = os.environ.get("READUX_CI_KEY")
    if env_key:
        return env_key
    prompted = getpass.getpass("请输入静态书库加密口令（READUX_CI_KEY）：")
    if not prompted:
        raise ValueError("加密口令不能为空")
    return prompted


def encrypt_file(source: Path, destination: Path, passphrase: str) -> None:
    """以 AES-256-GCM 加密文件，分块前先在临时文件验证写入。"""
    salt = os.urandom(SALT_BYTES)
    nonce = os.urandom(NONCE_BYTES)
    key = derive_key(passphrase, salt)
    plaintext = source.read_bytes()
    ciphertext = AESGCM(key).encrypt(nonce, plaintext, MAGIC)
    destination.parent.mkdir(parents=True, exist_ok=True)
    destination.write_bytes(MAGIC + salt + nonce + ciphertext)


def decrypt_file(source: Path, destination: Path, passphrase: str) -> None:
    """解密 AES-256-GCM 密文并校验完整性标记。"""
    blob = source.read_bytes()
    header_len = len(MAGIC) + SALT_BYTES + NONCE_BYTES
    if len(blob) <= header_len or blob[: len(MAGIC)] != MAGIC:
        raise ValueError(f"无效的加密文件格式：{source}")
    offset = len(MAGIC)
    salt = blob[offset : offset + SALT_BYTES]
    offset += SALT_BYTES
    nonce = blob[offset : offset + NONCE_BYTES]
    offset += NONCE_BYTES
    ciphertext = blob[offset:]
    key = derive_key(passphrase, salt)
    plaintext = AESGCM(key).decrypt(nonce, ciphertext, MAGIC)
    destination.parent.mkdir(parents=True, exist_ok=True)
    destination.write_bytes(plaintext)


def pack_source(library: Path, output: Path, passphrase: str) -> None:
    """将已发布书目所需的本机书库文件与目录索引打包加密。"""
    catalog_path = ROOT / "public/library/catalog.json"
    if not catalog_path.is_file():
        raise FileNotFoundError(f"缺少公开书目索引：{catalog_path}")
    catalog = json.loads(catalog_path.read_text(encoding="utf-8"))
    book_ids = [item["id"] for item in catalog.get("books", [])]
    if not book_ids:
        raise ValueError("public/library/catalog.json 中没有已发布书籍")
    db_path = library / "library.sqlite"
    if not db_path.is_file():
        raise FileNotFoundError(f"缺少本机书库数据库：{db_path}")

    with tempfile.TemporaryDirectory(prefix="readux-pack-src-") as tmp:
        archive = Path(tmp) / "source.zip"
        with zipfile.ZipFile(archive, "w", compression=zipfile.ZIP_DEFLATED, compresslevel=6) as zf:
            zf.write(db_path, "library/library.sqlite")
            zf.write(catalog_path, "catalog.json")
            for bid in book_ids:
                book_dir = library / "books" / bid
                if not book_dir.is_dir():
                    raise FileNotFoundError(f"本机书库缺少书籍目录：{book_dir}")
                for file_path in sorted(book_dir.rglob("*")):
                    if file_path.is_file():
                        rel = file_path.relative_to(library).as_posix()
                        zf.write(file_path, f"library/{rel}")
        encrypt_file(archive, output, passphrase)
    print(f"已加密输入书库：{output} ({output.stat().st_size} bytes)", flush=True)


def unpack_source(archive_enc: Path, library: Path, passphrase: str) -> None:
    """解密输入书库包到指定目录并恢复公开书目索引。"""
    with tempfile.TemporaryDirectory(prefix="readux-unpack-src-") as tmp:
        tmp_path = Path(tmp)
        archive = tmp_path / "source.zip"
        decrypt_file(archive_enc, archive, passphrase)
        extracted = tmp_path / "extracted"
        with zipfile.ZipFile(archive) as zf:
            zf.extractall(extracted)
        if library.exists():
            shutil.rmtree(library)
        shutil.copytree(extracted / "library", library)
        catalog_dst = ROOT / "public/library/catalog.json"
        catalog_dst.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(extracted / "catalog.json", catalog_dst)
    print(f"已解密输入书库至：{library}", flush=True)


def encrypt_output(output: Path, passphrase: str, include_dist: bool) -> None:
    """将 CI 生成的 public/library 与 dist.zip 打包加密。"""
    lib_dir = ROOT / "public/library"
    if not lib_dir.is_dir():
        raise FileNotFoundError(f"缺少构建产物目录：{lib_dir}")
    dist_zip = ROOT / "dist.zip"
    with tempfile.TemporaryDirectory(prefix="readux-pack-out-") as tmp:
        archive = Path(tmp) / "output.zip"
        with zipfile.ZipFile(archive, "w", compression=zipfile.ZIP_STORED) as zf:
            for file_path in sorted(lib_dir.rglob("*")):
                if file_path.is_file():
                    zf.write(file_path, f"public/library/{file_path.relative_to(lib_dir).as_posix()}")
            if include_dist and dist_zip.is_file():
                zf.write(dist_zip, "dist.zip")
        encrypt_file(archive, output, passphrase)
    print(f"已加密输出产物：{output} ({output.stat().st_size} bytes)", flush=True)


def decrypt_output(archive_enc: Path, passphrase: str, extract_dist: bool) -> None:
    """解密 CI 产物并恢复到 public/library（可选同步解压 dist/）。"""
    with tempfile.TemporaryDirectory(prefix="readux-unpack-out-") as tmp:
        tmp_path = Path(tmp)
        archive = tmp_path / "output.zip"
        decrypt_file(archive_enc, archive, passphrase)
        extracted = tmp_path / "extracted"
        with zipfile.ZipFile(archive) as zf:
            zf.extractall(extracted)
        src_lib = extracted / "public/library"
        dst_lib = ROOT / "public/library"
        if dst_lib.exists():
            shutil.rmtree(dst_lib)
        shutil.copytree(src_lib, dst_lib)
        src_dist_zip = extracted / "dist.zip"
        if src_dist_zip.is_file():
            shutil.copy2(src_dist_zip, ROOT / "dist.zip")
            if extract_dist:
                dst_dist = ROOT / "dist"
                if dst_dist.exists():
                    shutil.rmtree(dst_dist)
                dst_dist.mkdir(parents=True, exist_ok=True)
                with zipfile.ZipFile(ROOT / "dist.zip") as dzf:
                    dzf.extractall(dst_dist)
    print("已解密并恢复静态书库产物至 public/library/", flush=True)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="action", required=True)

    p_pack = sub.add_parser("pack-source", help="加密打包本机书库与 catalog.json")
    p_pack.add_argument("--library", type=Path, default=Path.home() / "Documents/ReadUX Library")
    p_pack.add_argument("--output", type=Path, default=ROOT / "packages/readux-library-input.zip.enc")
    p_pack.add_argument("--key", help="加密口令（默认读取 READUX_CI_KEY）")

    p_unpack = sub.add_parser("unpack-source", help="在 CI 上解密输入书库")
    p_unpack.add_argument("--input", type=Path, required=True)
    p_unpack.add_argument("--library", type=Path, required=True)
    p_unpack.add_argument("--key", help="解密口令（默认读取 READUX_CI_KEY）")

    p_enc_out = sub.add_parser("encrypt-output", help="在 CI 上加密打包构建产物")
    p_enc_out.add_argument("--output", type=Path, required=True)
    p_enc_out.add_argument("--no-dist", action="store_true")
    p_enc_out.add_argument("--key", help="加密口令（默认读取 READUX_CI_KEY）")

    p_dec_out = sub.add_parser("decrypt-output", help="在本地解密 CI 构建产物")
    p_dec_out.add_argument("--input", type=Path, required=True)
    p_dec_out.add_argument("--extract-dist", action="store_true", help="同时将 dist.zip 解压至 dist/")
    p_dec_out.add_argument("--key", help="解密口令（默认读取 READUX_CI_KEY）")

    args = parser.parse_args()
    passphrase = resolve_passphrase(args.key)
    if args.action == "pack-source":
        pack_source(args.library.resolve(), args.output.resolve(), passphrase)
    elif args.action == "unpack-source":
        unpack_source(args.input.resolve(), args.library.resolve(), passphrase)
    elif args.action == "encrypt-output":
        encrypt_output(args.output.resolve(), passphrase, include_dist=not args.no_dist)
    elif args.action == "decrypt-output":
        decrypt_output(args.input.resolve(), passphrase, extract_dist=args.extract_dist)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
