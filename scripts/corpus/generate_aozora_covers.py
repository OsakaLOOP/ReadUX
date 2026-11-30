"""为青空文库无封面书籍生成日文文库本风格 PNG 封面并写入书库索引。"""
from __future__ import annotations

import argparse
import hashlib
import json
from pathlib import Path
import sqlite3
from PIL import Image, ImageDraw, ImageFont

# 典雅文库本封面配色方案（主底色、左侧书脊色、边框/辅色、标题文字色）
PALETTES = [
    ("#2F4F44", "#223931", "#E2D7A7", "#FFFDF4"),  # 深松绿（对齐 ReadUX 预览封面）
    ("#2C3E55", "#1F2C3D", "#DFD4AC", "#FFFDF6"),  # 藏青蓝
    ("#583037", "#402127", "#E6D8B0", "#FFFBF2"),  # 葡萄茶
    ("#3A3B42", "#28292E", "#DCD3B2", "#FDFBF5"),  # 墨灰
    ("#4E4731", "#383322", "#E5D9AD", "#FFFDF4"),  # 焦茶/橄榄
    ("#2A4B52", "#1D363B", "#DCE2C8", "#F9FCF7"),  # 青瓷深蓝
    ("#49354E", "#342538", "#E3D4BC", "#FDF9F4"),  # 紫绀
    ("#633D2E", "#482B20", "#E8D9B5", "#FFFBF3"),  # 柿渋棕
]

FONT_TITLE_CANDIDATES = [
    r"C:\Windows\Fonts\yumindb.ttf",
    r"C:\Windows\Fonts\yumin.ttf",
    r"C:\Windows\Fonts\BIZ-UDMinchoM.ttc",
    r"C:\Windows\Fonts\msmincho.ttc",
]
FONT_SUB_CANDIDATES = [
    r"C:\Windows\Fonts\yumin.ttf",
    r"C:\Windows\Fonts\YuGothM.ttc",
    r"C:\Windows\Fonts\meiryo.ttc",
]


def _pick_font(candidates: list[str], size: int) -> ImageFont.FreeTypeFont:
    for p in candidates:
        if Path(p).is_file():
            return ImageFont.truetype(p, size=size)
    return ImageFont.load_default()


def _wrap_japanese_title(title: str, font: ImageFont.FreeTypeFont, max_width: int, draw: ImageDraw.ImageDraw) -> list[str]:
    title = title.strip()
    if not title:
        return ["無題"]
    lines: list[str] = []
    cur = ""
    for ch in title:
        if ch in ("\n", "\r"):
            if cur:
                lines.append(cur)
                cur = ""
            continue
        candidate = cur + ch
        bbox = draw.textbbox((0, 0), candidate, font=font)
        if bbox[2] - bbox[0] <= max_width or not cur:
            cur = candidate
        else:
            # 优先在空格或分隔标点后折行
            split_idx = -1
            for sep in (" ", "\u3000", "・", "―", "：", "（"):
                pos = cur.rfind(sep)
                if pos >= max(1, len(cur) // 2):
                    split_idx = pos + (1 if sep != "（" else 0)
                    break
            if split_idx > 0:
                lines.append(cur[:split_idx].strip())
                cur = (cur[split_idx:] + ch).lstrip()
            else:
                lines.append(cur)
                cur = ch
    if cur:
        lines.append(cur)
    if len(lines) > 3:
        lines = lines[:3]
        lines[2] = lines[2][:-1] + "…" if len(lines[2]) > 1 else "…"
    return lines


def render_bunko_cover(title: str, author: str, out_path: Path, *, seed_key: str) -> tuple[int, int]:
    width, height = 450, 600
    digest = int(hashlib.sha256(seed_key.encode("utf-8")).hexdigest()[:8], 16)
    bg, spine, accent, fg = PALETTES[digest % len(PALETTES)]

    img = Image.new("RGB", (width, height), bg)
    draw = ImageDraw.Draw(img)

    # 左侧书脊压痕与折线质感
    draw.rectangle([0, 0, 34, height], fill=spine)
    draw.line([(36, 0), (36, height)], fill=accent, width=1)

    # 文库本外框（双线边距）
    draw.rectangle([58, 36, width - 34, height - 36], outline=accent, width=2)
    draw.rectangle([65, 43, width - 41, height - 43], outline=accent, width=1)

    # 标题区自适应字号与折行（避开书脊与左右内框）
    center_x = (65 + (width - 41)) // 2
    max_text_w = (width - 41) - 65 - 40
    title_size = 38 if len(title) <= 8 else (32 if len(title) <= 16 else 27)
    title_font = _pick_font(FONT_TITLE_CANDIDATES, title_size)
    lines = _wrap_japanese_title(title, title_font, max_text_w, draw)
    while len(lines) > 2 and title_size > 24:
        title_size -= 2
        title_font = _pick_font(FONT_TITLE_CANDIDATES, title_size)
        lines = _wrap_japanese_title(title, title_font, max_text_w, draw)

    line_heights = []
    for ln in lines:
        bb = draw.textbbox((0, 0), ln, font=title_font)
        line_heights.append(bb[3] - bb[1])
    line_gap = 14
    total_title_h = sum(line_heights) + line_gap * max(0, len(lines) - 1)
    y = max(118, 200 - total_title_h // 2)

    for ln, lh in zip(lines, line_heights):
        bb = draw.textbbox((0, 0), ln, font=title_font)
        tw = bb[2] - bb[0]
        draw.text((center_x - tw // 2, y - bb[1]), ln, font=title_font, fill=fg)
        y += lh + line_gap

    # 装饰分割线
    rule_y = max(y + 18, 310)
    draw.line([(center_x - 84, rule_y), (center_x + 84, rule_y)], fill=accent, width=2)
    draw.line([(center_x - 48, rule_y + 10), (center_x + 48, rule_y + 10)], fill=accent, width=1)

    # 作者名
    author_text = (author or "青空文庫").strip()
    author_font = _pick_font(FONT_SUB_CANDIDATES, 22 if len(author_text) <= 12 else 18)
    abb = draw.textbbox((0, 0), author_text, font=author_font)
    aw = abb[2] - abb[0]
    draw.text((center_x - aw // 2, rule_y + 34 - abb[1]), author_text, font=author_font, fill=accent)

    # 底部青空文库标识
    badge = "青 空 文 庫"
    badge_font = _pick_font(FONT_SUB_CANDIDATES, 17)
    bbb = draw.textbbox((0, 0), badge, font=badge_font)
    bw = bbb[2] - bbb[0]
    draw.text((center_x - bw // 2, height - 92 - bbb[1]), badge, font=badge_font, fill=accent)

    out_path.parent.mkdir(parents=True, exist_ok=True)
    img.save(out_path, format="PNG", optimize=True)
    return width, height


def apply_covers_to_library(library_dir: Path, *, overwrite: bool = False) -> dict:
    db_path = library_dir / "library.sqlite"
    conn = sqlite3.connect(db_path)
    rows = conn.execute(
        "SELECT id, title, author, format, cover_path FROM books WHERE format = 'markdown'"
    ).fetchall()

    generated = 0
    skipped = 0
    for book_id, title, author, _fmt, existing_cover in rows:
        rel_cover = f"books/{book_id}/assets/cover.png"
        abs_cover = library_dir / rel_cover
        if existing_cover and not overwrite and (library_dir / existing_cover).is_file():
            skipped += 1
            continue
        w, h = render_bunko_cover(title, author, abs_cover, seed_key=author or book_id)
        conn.execute("UPDATE books SET cover_path = ?2 WHERE id = ?1", (book_id, rel_cover))
        conn.execute(
            """
            INSERT INTO resources (book_id, position, href, relative_path, media_type, width, height)
            VALUES (?1, 0, 'assets/cover.png', ?2, 'image/png', ?3, ?4)
            ON CONFLICT(book_id, href) DO UPDATE SET
                relative_path = excluded.relative_path,
                media_type = excluded.media_type,
                width = excluded.width,
                height = excluded.height
            """,
            (book_id, rel_cover, w, h),
        )
        generated += 1

    conn.commit()
    conn.close()
    return {"total_markdown_books": len(rows), "generated": generated, "skipped": skipped}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--library", type=Path, default=Path.home() / "Documents/ReadUX Library")
    parser.add_argument("--overwrite", action="store_true")
    parser.add_argument("--preview-dir", type=Path, default=None, help="仅导出 3 张样例到指定目录预览")
    args = parser.parse_args()

    if args.preview_dir is not None:
        args.preview_dir.mkdir(parents=True, exist_ok=True)
        samples = [
            ("こころ", "夏目漱石"),
            ("ドグラ・マグラ", "夢野久作"),
            ("ワーニャ伯父さん ――田園生活の情景　四幕――", "神西清"),
        ]
        for idx, (t, a) in enumerate(samples):
            render_bunko_cover(t, a, args.preview_dir / f"sample_{idx}.png", seed_key=a)
        print(f"Preview written to {args.preview_dir}")
        return

    res = apply_covers_to_library(args.library, overwrite=args.overwrite)
    print(json.dumps(res, ensure_ascii=False))


if __name__ == "__main__":
    main()
