"""青空文库批量拉取、排行筛选与 ReadUX 规范 Markdown 转换管线。"""
from __future__ import annotations

import argparse
from concurrent.futures import ThreadPoolExecutor, as_completed
import csv
from html.parser import HTMLParser
import io
import json
from pathlib import Path
import re
import time
import unicodedata
import urllib.parse
import urllib.request
import zipfile

CATALOG_ZIP_URL = "https://www.aozora.gr.jp/index_pages/list_person_all_extended_utf8.zip"
RANKING_INDEX_URL = "https://www.aozora.gr.jp/access_ranking/"
USER_AGENT = "ReadUX-Corpus/1.0 (+https://github.com/OsakaLOOP/ReadUX)"

KANJI_RE = re.compile(r"[\u3400-\u4dbf\u4e00-\u9fff\uf900-\ufaff々〇]")
KANA_CHAR_RE = re.compile(r"[\u3041-\u3096\u309d-\u309f\u30a1-\u30fa\u30fd-\u30ffー]")
KANA_RE = re.compile(r"^[\u3041-\u3096\u309d-\u309f\u30a1-\u30fa\u30fd-\u30ffー]+$")
BAR_RUBY_RE = re.compile(r"｜([^《》\n]+)《([^》\n]+)》")
PLAIN_RUBY_RE = re.compile(r"([\u3400-\u4dbf\u4e00-\u9fff\uf900-\ufaff々〇]+)《([^》\n]+)》")
GAIJI_WITH_RUBY_RE = re.compile(r"※［＃([^］]*)］《([^》\n]+)》")
GAIJI_RE = re.compile(r"※［＃([^］]*)］")
JIS_CODE_RE = re.compile(r"(?:^|[^\d])([12])-(\d{1,2})-(\d{1,2})(?:$|[^\d])")
UNICODE_CODE_RE = re.compile(r"U\+([0-9A-Fa-f]{4,6})")
HEADING_BLOCK_RE = re.compile(r"［＃(?:同行|窓)?(大|中|小)見出し］(.*?)［＃(?:ここで)?(?:同行|窓)?\1見出し終わり］")
HEADING_INLINE_RE = re.compile(r"［＃「([^」]+)」は(?:同行|窓)?(大|中|小)見出し］")
NOTE_RE = re.compile(r"［＃[^］]*］")


class _RankingParser(HTMLParser):
    def __init__(self, base_url: str):
        super().__init__()
        self.base_url = base_url
        self.rows: list[dict] = []
        self._in_tr = False
        self._in_td = False
        self._current_tds: list[str] = []
        self._current_links: list[str] = []
        self._buf: list[str] = []
        self.discovered_ranking_links: list[str] = []

    def handle_starttag(self, tag, attrs):
        attr = dict(attrs)
        if tag == "a" and "href" in attr:
            href = urllib.parse.urljoin(self.base_url, attr["href"])
            if re.search(r"/access_ranking/\d{4}(?:_\d{2})?_txt\.html", href):
                self.discovered_ranking_links.append(href)
            if self._in_td:
                self._current_links.append(href)
        elif tag == "tr":
            self._in_tr = True
            self._current_tds = []
            self._current_links = []
        elif tag in ("td", "th") and self._in_tr:
            self._in_td = True
            self._buf = []

    def handle_data(self, data):
        if self._in_td:
            self._buf.append(data)

    def handle_endtag(self, tag):
        if tag in ("td", "th") and self._in_td:
            self._current_tds.append("".join(self._buf).strip())
            self._in_td = False
        elif tag == "tr" and self._in_tr:
            self._in_tr = False
            card_url = next((u for u in self._current_links if re.search(r"/cards/\d+/card\d+\.html", u)), None)
            if card_url and len(self._current_tds) >= 3:
                m = re.search(r"card(\d+)\.html", card_url)
                rank_match = re.search(r"\d+", self._current_tds[0])
                if m and rank_match:
                    self.rows.append({
                        "rank": int(rank_match.group(0)),
                        "work_id": m.group(1).lstrip("0") or "0",
                        "work_id_raw": m.group(1),
                        "title": self._current_tds[1],
                        "author": self._current_tds[2] if len(self._current_tds) > 2 else "",
                        "card_url": card_url,
                    })


def http_get_bytes(url: str, timeout: int = 25, retries: int = 2) -> bytes:
    last_exc: Exception | None = None
    for attempt in range(retries + 1):
        try:
            req = urllib.request.Request(url, headers={"User-Agent": USER_AGENT})
            with urllib.request.urlopen(req, timeout=timeout) as resp:
                return resp.read()
        except Exception as exc:
            last_exc = exc
            if attempt < retries:
                time.sleep(0.5 * (attempt + 1))
    raise last_exc  # type: ignore[misc]


def ensure_catalog(cache_dir: Path, refresh: bool = False) -> Path:
    cache_dir.mkdir(parents=True, exist_ok=True)
    csv_path = cache_dir / "list_person_all_extended_utf8.csv"
    if csv_path.is_file() and not refresh:
        return csv_path
    raw_zip = http_get_bytes(CATALOG_ZIP_URL, timeout=60)
    with zipfile.ZipFile(io.BytesIO(raw_zip)) as zf:
        member = next(name for name in zf.namelist() if name.endswith(".csv"))
        csv_path.write_bytes(zf.read(member))
    return csv_path


def load_catalog_index(csv_path: Path) -> dict[str, dict]:
    index: dict[str, dict] = {}
    with csv_path.open("r", encoding="utf-8-sig", newline="") as f:
        reader = csv.DictReader(f)
        for row in reader:
            wid = (row.get("作品ID") or "").strip().lstrip("0") or "0"
            if wid not in index:
                index[wid] = row
    return index


def fetch_aozora_ranking_links() -> list[str]:
    index_html = http_get_bytes(RANKING_INDEX_URL).decode("utf-8", errors="replace")
    parser = _RankingParser(RANKING_INDEX_URL)
    parser.feed(index_html)
    candidates = sorted(set(parser.discovered_ranking_links), reverse=True)
    if not candidates:
        raise RuntimeError("未能从青空文库排行首页发现 txt 排行链接")
    return candidates


def fetch_aozora_ranking(ranking_url: str | None = None, *, ranking_pages: int = 1) -> list[dict]:
    if ranking_url is not None:
        html = http_get_bytes(ranking_url).decode("utf-8", errors="replace")
        parser = _RankingParser(ranking_url)
        parser.feed(html)
        return parser.rows
    candidates = fetch_aozora_ranking_links()
    # 优先选择年度榜单（如 2022_txt.html），再补充其余年度/月度榜单
    annual = [u for u in candidates if re.search(r"/access_ranking/\d{4}_txt\.html$", u)]
    monthly = [u for u in candidates if u not in annual]
    ordered = annual + monthly
    rows: list[dict] = []
    seen_wids: set[str] = set()
    for url in ordered[: max(1, ranking_pages)]:
        html = http_get_bytes(url).decode("utf-8", errors="replace")
        parser = _RankingParser(url)
        parser.feed(html)
        for row in parser.rows:
            if row["work_id"] not in seen_wids:
                seen_wids.add(row["work_id"])
                rows.append({**row, "ranking_source": url})
    return rows


def decode_aozora_zip(zip_bytes: bytes) -> str:
    with zipfile.ZipFile(io.BytesIO(zip_bytes)) as zf:
        txt_names = [n for n in zf.namelist() if n.lower().endswith(".txt")]
        if not txt_names:
            raise ValueError("青空文库 ZIP 中未包含 .txt 文件")
        raw = zf.read(txt_names[0])
    for enc in ("cp932", "shift_jis", "utf-8", "euc_jp"):
        try:
            return raw.decode(enc)
        except UnicodeDecodeError:
            continue
    return raw.decode("cp932", errors="replace")


def _jis_to_char(plane: int, ku: int, ten: int) -> str | None:
    if not (1 <= ku <= 94 and 1 <= ten <= 94):
        return None
    if plane == 1:
        raw = bytes([0xA0 + ku, 0xA0 + ten])
    elif plane == 2:
        raw = bytes([0x8F, 0xA0 + ku, 0xA0 + ten])
    else:
        return None
    try:
        return raw.decode("euc_jisx0213")
    except UnicodeDecodeError:
        return None


def _resolve_gaiji_desc(desc: str) -> str:
    """解析青空文库外字注记（U+码位、JIS X 0213 面区点及常见符号说明）。"""
    m_uni = UNICODE_CODE_RE.search(desc)
    if m_uni:
        try:
            return chr(int(m_uni.group(1), 16))
        except ValueError:
            pass
    m_jis = JIS_CODE_RE.search(desc)
    if m_jis:
        ch = _jis_to_char(int(m_jis.group(1)), int(m_jis.group(2)), int(m_jis.group(3)))
        if ch:
            return ch
    if "二の字点" in desc:
        return "〻"
    if "くの字点" in desc:
        return "〴〵" if "濁点" in desc else "〳〵"
    m_dakuten = re.search(r"濁点付き(?:片仮名|平仮名)([^\s、，]+)", desc)
    if m_dakuten:
        return unicodedata.normalize("NFC", m_dakuten.group(1)[0] + "\u3099")
    m_handakuten = re.search(r"半濁点付き(?:片仮名|平仮名)([^\s、，]+)", desc)
    if m_handakuten:
        return unicodedata.normalize("NFC", m_handakuten.group(1)[0] + "\u309a")
    m_small = re.search(r"小書き(?:平仮名|片仮名)([^\s、，]+)", desc)
    if m_small:
        return m_small.group(1)[0]
    return ""


def _replace_gaiji_with_ruby(match: re.Match) -> str:
    desc, reading = match.group(1), match.group(2)
    resolved = _resolve_gaiji_desc(desc)
    if resolved:
        if KANJI_RE.search(resolved) and KANA_RE.match(reading):
            return f"{resolved}《{reading}》"
        return resolved
    # 无法映射至字符的外字附带读音时回退为读音，避免残留 ※《...》 污染分词
    return reading if KANA_RE.match(reading) else ""


def _replace_gaiji(match: re.Match) -> str:
    return _resolve_gaiji_desc(match.group(1))


def _replace_bar_ruby(match: re.Match) -> str:
    base, reading = match.group(1), match.group(2)
    if KANJI_RE.search(base) and KANA_RE.match(reading):
        return f"{base}《{reading}》"
    return base


def _replace_plain_ruby(match: re.Match) -> str:
    base, reading = match.group(1), match.group(2)
    if KANA_RE.match(reading):
        return f"{base}《{reading}》"
    return base


def convert_aozora_text_to_markdown(raw_text: str, metadata: dict) -> str:
    text = raw_text.replace("\r\n", "\n").replace("\r", "\n")
    lines = text.split("\n")

    # 剥离青空文库固定分隔线内的注记说明头，并校验其确为青空注记栏
    sep_indices = [i for i, ln in enumerate(lines[:120]) if re.match(r"^-{10,}$", ln.strip())]
    if len(sep_indices) >= 2:
        header_block = "\n".join(lines[sep_indices[0] : sep_indices[1] + 1])
        if any(k in header_block for k in ("テキスト中に現れる記号", "ルビ", "入力者注", "外字")):
            lines = lines[sep_indices[1] + 1 :]
    if lines:
        while lines and not lines[0].strip():
            lines.pop(0)
        if len(lines) >= 1:
            base_title = (metadata.get("base_title") or metadata.get("title") or "").strip()
            author = (metadata.get("author") or "").strip()
            if base_title and lines[0].strip() == base_title:
                lines.pop(0)
            if lines and author and lines[0].strip().replace(" ", "").replace("\u3000", "") == author.replace(" ", "").replace("\u3000", ""):
                lines.pop(0)

    # 剥离底本与作成说明页脚
    body_lines = []
    for ln in lines:
        stripped = ln.strip()
        if stripped.startswith((
            "底本：",
            "底本の親本：",
            "翻訳の底本：",
            "入力：",
            "校正：",
            "青空文庫作成ファイル：",
            "このファイルは、インターネットの図書館、青空文庫",
        )):
            break
        body_lines.append(ln)

    body = "\n".join(body_lines)
    # 优先处理带读音的外字注记，再处理普通外字注记
    body = GAIJI_WITH_RUBY_RE.sub(_replace_gaiji_with_ruby, body)
    body = GAIJI_RE.sub(_replace_gaiji, body)
    # 处理成对起止的块级见出し注记
    body = HEADING_BLOCK_RE.sub(
        lambda m: f"{ {'大': '#', '中': '##', '小': '###'}[m.group(1)] } {m.group(2).strip()}",
        body,
    )

    # 将行内见出し注记转为 Markdown 标题，并规范化ルビ与清理注记
    processed_lines = []
    for ln in body.split("\n"):
        heading_match = HEADING_INLINE_RE.search(ln)
        if heading_match:
            target = heading_match.group(1)
            level = {"大": "#", "中": "##", "小": "###"}[heading_match.group(2)]
            cleaned = HEADING_INLINE_RE.sub("", ln).strip()
            cleaned = NOTE_RE.sub("", cleaned).strip()
            if cleaned == target or not cleaned:
                ln = f"{level} {target}"
            else:
                ln = cleaned
        ln = BAR_RUBY_RE.sub(_replace_bar_ruby, ln)
        ln = PLAIN_RUBY_RE.sub(_replace_plain_ruby, ln)
        ln = NOTE_RE.sub("", ln)
        # 清理青空残余的孤立ルビ起点符号 ｜ 及水平分隔线噪声
        ln = ln.replace("｜", "")
        ln = ln.lstrip("\u3000").rstrip()
        if re.match(r"^-{5,}$", ln):
            ln = ""
        processed_lines.append(ln)

    cleaned_body = re.sub(r"\n{3,}", "\n\n", "\n".join(processed_lines)).strip()
    title = (metadata.get("title") or "無題").replace('"', '\\"')
    author = (metadata.get("author") or "").replace('"', '\\"')
    pub_date = (metadata.get("date") or "").replace('"', '\\"')
    work_id = metadata.get("work_id") or ""
    frontmatter = [
        "---",
        f'title: "{title}"',
        f'author: "{author}"',
        'language: "ja"',
    ]
    if pub_date:
        frontmatter.append(f'date: "{pub_date}"')
    if work_id:
        frontmatter.append(f'source: "aozora:{work_id}"')
    frontmatter.append("---")
    return "\n".join(frontmatter) + "\n\n" + cleaned_body + "\n"


def evaluate_cleaned_markdown(md: str) -> dict:
    """评估清洗后 Markdown 正文的语言质量、假名规范性与残余标记。"""
    parts = md.split("---\n", 2)
    body = parts[2].strip() if len(parts) == 3 else md
    body_no_ruby = re.sub(r"《[^》\n]+》", "", body)
    chars_no_ws = [c for c in body_no_ruby if not c.isspace()]
    total_chars = len(body_no_ruby)
    non_ws = len(chars_no_ws)
    kanji_count = len(KANJI_RE.findall(body_no_ruby))
    kana_count = len(KANA_CHAR_RE.findall(body_no_ruby))
    ja_punct = sum(1 for c in chars_no_ws if c in "、。「」『』（）［］・…―！？：；　")
    ja_ratio = (kanji_count + kana_count + ja_punct) / max(1, non_ws)
    leftover_notes = len(NOTE_RE.findall(body))
    leftover_bar = body.count("｜")
    replacement_chars = body.count("\ufffd")
    # 统计未被 ReadUX prepare_text 剥离的非汉字基础ルビ
    non_kanji_ruby = 0
    for m in re.finditer(r"([^《》\n]*)《([^》\n]+)》", body):
        prefix, reading = m.group(1), m.group(2)
        if KANA_RE.match(reading) and not KANJI_RE.search(prefix[-8:] if prefix else ""):
            non_kanji_ruby += 1
    return {
        "body_chars": total_chars,
        "non_ws_chars": non_ws,
        "kanji_count": kanji_count,
        "kana_count": kana_count,
        "ja_ratio": round(ja_ratio, 4),
        "ruby_count": len(re.findall(r"《[^》\n]+》", body)),
        "leftover_notes": leftover_notes,
        "leftover_bar": leftover_bar,
        "replacement_chars": replacement_chars,
        "non_kanji_ruby": non_kanji_ruby,
    }


def safe_filename(text: str, max_len: int = 48) -> str:
    cleaned = re.sub(r'[\\/:*?"<>|\s]+', "_", text).strip("_")
    return cleaned[:max_len] or "book"


def format_aozora_list(items: list[dict], fmt: str = "markdown") -> str:
    if fmt == "json":
        return json.dumps(items, ensure_ascii=False, indent=2)
    if fmt == "table":
        lines = [f"{'Rank':>4}  {'ID':>6}  {'作品名':<24}  {'作者':<14}  {'仮名':<8}  {'図書カード / TXT URL'}"]
        lines.append("-" * 100)
        for it in items:
            lines.append(
                f"{it['rank']:>4}  {it['work_id']:>6}  {it['title'][:24]:<24}  {it['author'][:14]:<14}  {it['orthography'][:8]:<8}  {it['card_url']} | {it['txt_url']}"
            )
        return "\n".join(lines)
    lines = ["| 排名 | 作品ID | 作品名 | 作者 | 文字遣い | 图書カード / 文本ZIP |", "| ---: | ---: | --- | --- | --- | --- |"]
    for it in items:
        lines.append(
            f"| {it['rank']} | {it['work_id']} | {it['title']} | {it['author']} | {it['orthography']} | [Card]({it['card_url']}) / [TXT ZIP]({it['txt_url']}) |"
        )
    return "\n".join(lines)


def select_aozora_works(
    output_dir: Path,
    *,
    top: int = 30,
    ranking_url: str | None = None,
    ranking_pages: int = 1,
    modern_only: bool = True,
    refresh_catalog: bool = False,
    dedup_works: bool = True,
) -> list[dict]:
    output_dir.mkdir(parents=True, exist_ok=True)
    cache_dir = output_dir / "_cache"
    csv_path = ensure_catalog(cache_dir, refresh=refresh_catalog)
    catalog = load_catalog_index(csv_path)
    ranking = fetch_aozora_ranking(ranking_url, ranking_pages=ranking_pages)

    selected = []
    seen_keys: set[tuple[str, str]] = set()
    for seq, entry in enumerate(ranking, start=1):
        row = catalog.get(entry["work_id"])
        if not row:
            continue
        if (row.get("作品著作権フラグ") or "").strip() != "なし":
            continue
        if modern_only and (row.get("文字遣い種別") or "").strip() != "新字新仮名":
            continue
        txt_url = (row.get("テキストファイルURL") or "").strip()
        if not txt_url:
            continue
        base_title = (row.get("作品名") or entry["title"]).strip()
        subtitle = (row.get("副題") or "").strip()
        title = f"{base_title} {subtitle}".strip() if subtitle else base_title
        author = f"{(row.get('姓') or '').strip()}{(row.get('名') or '').strip()}".strip()
        dedup_key = (re.sub(r"[\s\u3000]+", "", title), re.sub(r"[\s\u3000]+", "", author))
        if dedup_works and dedup_key in seen_keys:
            continue
        seen_keys.add(dedup_key)
        selected.append({
            "work_id": entry["work_id"],
            "rank": entry["rank"],
            "selection_order": seq,
            "base_title": base_title,
            "subtitle": subtitle,
            "title": title,
            "author": author,
            "orthography": (row.get("文字遣い種別") or "").strip(),
            "ndc": (row.get("分類番号") or "").strip(),
            "published_at": (row.get("公開日") or "").strip(),
            "card_url": (row.get("図書カードURL") or entry["card_url"]).strip(),
            "txt_url": txt_url,
            "xhtml_url": (row.get("XHTML/HTMLファイルURL") or "").strip(),
        })
        if top > 0 and len(selected) >= top:
            break
    return selected


def _process_single_work(
    item: dict,
    books_dir: Path,
    *,
    min_chars: int,
    min_ja_ratio: float,
    delay: float,
    force_clean: bool,
    existing_item: dict | None,
) -> tuple[str, dict, str | None, dict | None]:
    wid = item["work_id"]
    title = item["title"]
    author = item["author"]
    txt_url = item["txt_url"]
    md_name = f"aozora_{int(wid):06d}_{safe_filename(title)}.md"
    md_path = books_dir / md_name

    # 若磁盘上已有规范 Markdown 且未要求强制重清洗，则直接复核质量并收录
    if not force_clean and md_path.is_file():
        if existing_item is not None and "quality" in existing_item:
            return ("skipped", item, None, existing_item)
        md = md_path.read_text(encoding="utf-8")
        quality = evaluate_cleaned_markdown(md)
        reject_reason = None
        if quality["body_chars"] < min_chars:
            reject_reason = f"too_short(<{min_chars})"
        elif quality["ja_ratio"] < min_ja_ratio:
            reject_reason = f"low_ja_ratio(<{min_ja_ratio})"
        elif quality["leftover_notes"] > 0 or quality["replacement_chars"] > 0:
            reject_reason = "leftover_markup_or_encoding"
        if reject_reason is None:
            record = {
                **item,
                "markdown_path": str(md_path),
                "characters": len(md),
                "quality": quality,
            }
            return ("skipped", item, None, record)

    try:
        zip_bytes = http_get_bytes(txt_url, timeout=25, retries=2)
        raw_txt = decode_aozora_zip(zip_bytes)
        md = convert_aozora_text_to_markdown(
            raw_txt,
            {
                "work_id": wid,
                "title": title,
                "base_title": item.get("base_title", title),
                "author": author,
                "date": item["published_at"],
            },
        )
        quality = evaluate_cleaned_markdown(md)
        reject_reason = None
        if quality["body_chars"] < min_chars:
            reject_reason = f"too_short(<{min_chars})"
        elif quality["ja_ratio"] < min_ja_ratio:
            reject_reason = f"low_ja_ratio(<{min_ja_ratio})"
        elif quality["leftover_notes"] > 0 or quality["replacement_chars"] > 0:
            reject_reason = "leftover_markup_or_encoding"

        if delay > 0:
            time.sleep(delay)

        if reject_reason is not None:
            if md_path.is_file():
                md_path.unlink()
            return ("filtered", item, f"{reject_reason} chars={quality['body_chars']}", None)

        md_path.write_text(md, encoding="utf-8")
        record = {
            **item,
            "markdown_path": str(md_path),
            "characters": len(md),
            "quality": quality,
        }
        return ("downloaded", item, md_name, record)
    except Exception as exc:
        return ("failed", item, str(exc), None)


def run_aozora_pipeline(
    output_dir: Path,
    *,
    top: int = 30,
    ranking_url: str | None = None,
    ranking_pages: int = 1,
    modern_only: bool = True,
    min_chars: int = 1500,
    min_ja_ratio: float = 0.65,
    delay: float = 0.1,
    workers: int = 4,
    refresh_catalog: bool = False,
    force_clean: bool = False,
    list_only: bool = False,
    list_format: str = "markdown",
) -> dict:
    output_dir.mkdir(parents=True, exist_ok=True)
    books_dir = output_dir / "markdown"
    selected = select_aozora_works(
        output_dir,
        top=top,
        ranking_url=ranking_url,
        ranking_pages=ranking_pages,
        modern_only=modern_only,
        refresh_catalog=refresh_catalog,
    )
    list_path = output_dir / "aozora_list.json"
    list_path.write_text(json.dumps({"books": selected}, ensure_ascii=False, indent=2), encoding="utf-8")

    if list_only:
        print(format_aozora_list(selected, list_format), flush=True)
        return {"selected": len(selected), "list_path": str(list_path), "list_only": True}

    books_dir.mkdir(parents=True, exist_ok=True)
    manifest_path = output_dir / "aozora_manifest.json"
    manifest = json.loads(manifest_path.read_text(encoding="utf-8")) if manifest_path.is_file() else {"books": []}
    existing_ids = {item["work_id"]: item for item in manifest["books"]}

    downloaded = 0
    skipped = 0
    filtered = 0
    failed = 0
    filtered_reasons: dict[str, int] = {}

    def _flush_manifest():
        manifest["books"] = sorted(existing_ids.values(), key=lambda x: x.get("selection_order", x["rank"]))
        manifest_path.write_text(json.dumps(manifest, ensure_ascii=False, indent=2), encoding="utf-8")

    with ThreadPoolExecutor(max_workers=max(1, workers)) as pool:
        futures = [
            pool.submit(
                _process_single_work,
                item,
                books_dir,
                min_chars=min_chars,
                min_ja_ratio=min_ja_ratio,
                delay=delay,
                force_clean=force_clean,
                existing_item=existing_ids.get(item["work_id"]),
            )
            for item in selected
        ]
        for fut in as_completed(futures):
            status, item, detail, record = fut.result()
            wid = item["work_id"]
            if status == "skipped":
                skipped += 1
                if record is not None:
                    existing_ids[wid] = record
            elif status == "downloaded":
                downloaded += 1
                if record is not None:
                    existing_ids[wid] = record
                if downloaded <= 15 or downloaded % 25 == 0:
                    chars = record["quality"]["body_chars"] if record else 0
                    print(
                        f"[青空文库] [{downloaded}] #{item['rank']} {item['title']} ({item['author']}) chars={chars} -> {detail}",
                        flush=True,
                    )
                if downloaded % 40 == 0:
                    _flush_manifest()
            elif status == "filtered":
                filtered += 1
                reason_key = (detail or "filtered").split(" ")[0]
                filtered_reasons[reason_key] = filtered_reasons.get(reason_key, 0) + 1
                existing_ids.pop(wid, None)
                print(f"[青空文库] 过滤 #{item['rank']} {item['title']} ({item['author']}): {detail}", flush=True)
            else:
                failed += 1
                print(f"[青空文库] 失败 #{item['rank']} {item['title']}: {detail}", flush=True)

    _flush_manifest()
    summary = {
        "selected": len(selected),
        "accepted_total": len(manifest["books"]),
        "downloaded": downloaded,
        "skipped": skipped,
        "filtered": filtered,
        "filtered_reasons": filtered_reasons,
        "failed": failed,
        "manifest": str(manifest_path),
    }
    print(json.dumps(summary, ensure_ascii=False), flush=True)
    return summary


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output-dir", type=Path, default=Path("data/corpus/aozora"))
    parser.add_argument("--top", type=int, default=30, help="最多选取作品数（<=0 表示不设上限）")
    parser.add_argument("--ranking-url", default=None)
    parser.add_argument("--ranking-pages", type=int, default=1, help="合并抓取的排行页数量")
    parser.add_argument("--include-old-kana", action="store_true", help="包含旧字旧仮名作品")
    parser.add_argument("--min-chars", type=int, default=1500, help="清洗后正文最小字符数阈值")
    parser.add_argument("--min-ja-ratio", type=float, default=0.65, help="日文字符最低占比")
    parser.add_argument("--delay", type=float, default=0.1)
    parser.add_argument("--workers", type=int, default=4, help="并发下载线程数")
    parser.add_argument("--refresh-catalog", action="store_true")
    parser.add_argument("--force-clean", action="store_true")
    parser.add_argument("--list-only", action="store_true", help="仅拉取目录与排行并输出列表及链接，不下载正文")
    parser.add_argument("--format", choices=["markdown", "table", "json"], default="markdown")
    args = parser.parse_args()
    run_aozora_pipeline(
        args.output_dir,
        top=args.top,
        ranking_url=args.ranking_url,
        ranking_pages=args.ranking_pages,
        modern_only=not args.include_old_kana,
        min_chars=args.min_chars,
        min_ja_ratio=args.min_ja_ratio,
        delay=args.delay,
        workers=args.workers,
        refresh_catalog=args.refresh_catalog,
        force_clean=args.force_clean,
        list_only=args.list_only,
        list_format=args.format,
    )


if __name__ == "__main__":
    main()
