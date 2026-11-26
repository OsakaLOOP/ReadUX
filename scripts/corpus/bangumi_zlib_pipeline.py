"""Bangumi 书籍榜单拉取与 Z-Library / 本地 EPUB 收件箱匹配管线。"""
from __future__ import annotations

import argparse
from difflib import SequenceMatcher
from getpass import getpass
import http.cookiejar
import json
import os
from pathlib import Path
import re
import time
import unicodedata
import urllib.error
import urllib.parse
import urllib.request
import xml.etree.ElementTree as ET
import zipfile

BANGUMI_API = "https://api.bgm.tv/v0"
BANGUMI_USER_AGENT = "ReadUX-Corpus/1.0 (https://github.com/OsakaLOOP/ReadUX)"
DEFAULT_ZLIB_SESSION = Path("data/corpus/.zlib_session.json")

DEFAULT_CATEGORY_TAGS = {
    "novel": ["轻小说", "小说", "日本文学"],
    "lightnovel": ["轻小说"],
    "literature": ["日本文学", "日本", "小说"],
    "all": [],
}
MANGA_EXCLUDE_TAGS = {"漫画", "画集", "公式书", "设定集", "同人志"}
NON_JAPANESE_TAGS = {"国产", "中国", "中国文学", "西方文学", "欧美", "俄罗斯", "俄国", "美国", "英国", "法国", "德国", "韩国", "朝鲜"}
JAPANESE_PUBLISHERS = (
    "講談社", "角川", "KADOKAWA", "集英社", "新潮社", "小学館", "文藝春秋",
    "徳間書店", "東京創元社", "早川書房", "宝島社", "河出書房", "筑摩書房",
    "岩波書店", "中央公論", "双葉社", "幻冬舎", "光文社", "ポプラ社",
    "電撃", "富士見", "MediaWorks", "エンターブレイン", "オーバーラップ", "ホビージャパン",
)
KANA_RE = re.compile(r"[\u3040-\u30ff]")

FULLWIDTH_TRANS = str.maketrans("０１２３４５６７８９（）［］〈〉《》「」『』．：", "0123456789()[]<>《》「」『』.:")
ROMAN_MAP = {
    "Ⅰ": "1", "Ⅱ": "2", "Ⅲ": "3", "Ⅳ": "4", "Ⅴ": "5", "Ⅵ": "6",
    "Ⅶ": "7", "Ⅷ": "8", "Ⅸ": "9", "Ⅹ": "10", "Ⅺ": "11", "Ⅻ": "12",
}
KANJI_NUM_MAP = {
    "一": "1", "壱": "1", "二": "2", "弐": "2", "三": "3", "参": "3",
    "四": "4", "五": "5", "六": "6", "七": "7", "八": "8", "九": "9",
    "十": "10", "十一": "11", "十二": "12",
}
OMNIBUS_RE = re.compile(r"(合本版?|全\s*\d*\s*巻|全巻セット|コンプリート|Complete)", re.IGNORECASE)
VOLUME_PATTERNS = [
    re.compile(r"第\s*(\d+(?:\.\d+)?)\s*[巻部話]"),
    re.compile(r"第\s*([一二三四五六七八九十壱弐参]+)\s*[巻部話]"),
    re.compile(r"([一二三四五六七八九十壱弐参]+)ノ巻"),
    re.compile(r"\b(?:vol\.?|volume)\s*0*(\d+(?:\.\d+)?)\b", re.IGNORECASE),
    re.compile(r"[\(\[<（〈]\s*(?:vol\.?|v\.?|巻)?\s*0*(\d+(?:\.\d+)?)\s*[\)\]>）〉]", re.IGNORECASE),
    re.compile(r"[\(\[<（〈]\s*(上|中|下|前編?|後編?|外伝|短編集)\s*[\)\]>）〉]"),
    re.compile(r"(?:^|[\s・\-—])(上|中|下|前編?|後編?)\s*$"),
    re.compile(r"(\d+(?:\.\d+)?)\s*$"),
]
MID_VOLUME_RE = re.compile(r"^(.{2,}?)\s+0*(\d{1,3}(?:\.\d+)?)\s+([^\d\s].*)$")
LEADING_AUTHOR_BRACKET_RE = re.compile(r"^(?:[\[【][^\]】]{1,24}[\]】]\s*)+")
IMPRINT_RE = re.compile(r"[\(\[<（〈][^()\[\]<>（）〈〉]*(?:文庫|ノベルス|ブックス|単行本|電撃|角川|講談社|新潮|集英社|小学館|早川|創元|MF|GA|HJ|ガガガ)[^()\[\]<>（）〈〉]*[\)\]>）〉]")


def parse_title_and_volume(raw_title: str) -> dict:
    """解析书名中的主体标题、分卷标识与合本标记。"""
    s = unicodedata.normalize("NFKC", raw_title or "").translate(FULLWIDTH_TRANS).strip()
    s = LEADING_AUTHOR_BRACKET_RE.sub("", s).strip()
    for rom, num in ROMAN_MAP.items():
        s = s.replace(rom, f" {num}")
    is_omnibus = bool(OMNIBUS_RE.search(s))
    cleaned = IMPRINT_RE.sub(" ", s)
    cleaned = OMNIBUS_RE.sub(" ", cleaned).strip()

    volume_key = None
    base = cleaned
    for pat in VOLUME_PATTERNS:
        m = pat.search(cleaned)
        if m:
            val = m.group(1)
            volume_key = KANJI_NUM_MAP.get(val, val)
            if volume_key in ("前", "前編"):
                volume_key = "前"
            elif volume_key in ("後", "後編"):
                volume_key = "後"
            base = (cleaned[: m.start()] + " " + cleaned[m.end() :]).strip()
            break
    if volume_key is None:
        mid = MID_VOLUME_RE.match(cleaned)
        if mid:
            base = mid.group(1).strip()
            volume_key = mid.group(2)
    if volume_key is not None and re.fullmatch(r"0+\d+(?:\.\d+)?", volume_key):
        volume_key = str(int(volume_key)) if "." not in volume_key else volume_key.lstrip("0")
    # 剥离常见副标题分隔（如 "付喪堂骨董店<7>―“不思議”..."）中的副标题部分以便主体对齐
    base_core = re.split(r"\s*[―—\-:：]\s*", base, maxsplit=1)[0].strip() or base
    return {
        "raw": raw_title,
        "base_title": base_core,
        "full_base": base,
        "volume_key": volume_key,
        "is_omnibus": is_omnibus,
        "is_series": volume_key is None and not is_omnibus,
    }


def volume_sort_key(vol_key: str | None) -> tuple[int, float, str]:
    if vol_key is None:
        return (2, 0.0, "")
    order_map = {"上": 1.0, "前": 1.0, "中": 2.0, "下": 3.0, "後": 3.0}
    if vol_key in order_map:
        return (0, order_map[vol_key], vol_key)
    try:
        return (0, float(vol_key), vol_key)
    except ValueError:
        return (1, 0.0, vol_key)


def build_zlib_search_url(domain: str, query: str) -> str:
    base = (domain or "https://z-library.sk").strip()
    if not base.startswith("http"):
        base = f"https://{base}"
    base = base.rstrip("/")
    q = urllib.parse.quote(query)
    return f"{base}/s/{q}?languages%5B%5D=japanese&extensions%5B%5D=epub"


def is_japanese_subject(detail: dict, infobox: list[dict] | None = None) -> bool:
    name = (detail.get("name") or "").strip()
    tags = {t.get("name", "") if isinstance(t, dict) else str(t) for t in (detail.get("tags") or [])}
    if tags & NON_JAPANESE_TAGS:
        return False
    if KANA_RE.search(name):
        return True
    if tags & {"日本", "轻小说", "日本文学", "日轻", "文庫"}:
        return True
    if infobox is not None:
        isbn = _extract_infobox_field(infobox, ("ISBN", "isbn")).replace("-", "")
        if isbn.startswith("9784") or (len(isbn) == 10 and isbn.startswith("4")):
            return True
        pub = _extract_infobox_field(infobox, ("出版社", "连载杂志"))
        if KANA_RE.search(pub) or any(p in pub for p in JAPANESE_PUBLISHERS):
            return True
    # 若标题仅含非中日韩文字（如西里尔、拉丁字母），排除
    if re.search(r"[\u0400-\u04ff]", name) or (name.isascii() and not (tags & {"日本", "轻小说"})):
        return False
    return False


def _bgm_request(path: str, payload: dict | None = None, token: str | None = None) -> dict:
    url = BANGUMI_API + path
    headers = {
        "User-Agent": BANGUMI_USER_AGENT,
        "Accept": "application/json",
    }
    if token:
        headers["Authorization"] = f"Bearer {token}"
    data = None
    if payload is not None:
        headers["Content-Type"] = "application/json"
        data = json.dumps(payload, ensure_ascii=False).encode("utf-8")
    req = urllib.request.Request(url, data=data, headers=headers, method="POST" if data else "GET")
    with urllib.request.urlopen(req, timeout=30) as resp:
        return json.loads(resp.read().decode("utf-8"))


def _extract_infobox_field(infobox: list[dict], keys: tuple[str, ...]) -> str:
    for item in infobox or []:
        if item.get("key") in keys:
            val = item.get("value")
            if isinstance(val, str):
                return val.strip()
            if isinstance(val, list):
                parts = [str(v.get("v") if isinstance(v, dict) else v).strip() for v in val]
                return ", ".join(p for p in parts if p)
    return ""


def fetch_bangumi_child_volumes(subject_id: int, base_name: str, token: str | None = None, delay: float = 0.25) -> list[dict]:
    """查询 Bangumi 关联条目，仅向下提取系列的单行本/分卷列表。"""
    try:
        relations = _bgm_request(f"/subjects/{subject_id}/subjects", token=token)
        time.sleep(delay)
    except Exception:
        return []
    if not isinstance(relations, list):
        return []
    volumes = []
    seen = set()
    for rel in relations:
        if rel.get("type") != 1:
            continue
        relation_name = (rel.get("relation") or "").strip()
        # "系列" 通常表示单行本向上指向母系列；母系列向下指向分卷时 relation 为 "单行本"
        if relation_name not in ("单行本", "番外篇"):
            continue
        cid = rel.get("id")
        cname = (rel.get("name") or "").strip()
        if not cid or cid in seen or not cname:
            continue
        seen.add(cid)
        parsed = parse_title_and_volume(cname)
        volumes.append({
            "bangumi_id": cid,
            "url": f"https://bgm.tv/subject/{cid}",
            "name": cname,
            "name_cn": (rel.get("name_cn") or "").strip(),
            "relation": relation_name,
            "volume_key": parsed["volume_key"],
            "is_omnibus": parsed["is_omnibus"],
            "status": "pending",
            "epub_path": None,
            "zlib_book_id": None,
            "zlib_hash": None,
            "zlib_url": None,
            "zlib_direct_url": None,
            "zlib_search_url": None,
            "zlib_title": None,
            "zlib_filesize": None,
            "error": None,
        })
    volumes.sort(key=lambda v: (volume_sort_key(v.get("volume_key")), v["bangumi_id"]))
    return volumes


def fetch_bangumi_rankings(
    output_path: Path,
    *,
    category: str = "novel",
    tags: list[str] | None = None,
    sort: str = "rank",
    top: int = 60,
    max_rank: int | None = 1000,
    min_rating_count: int = 20,
    japanese_only: bool = True,
    fetch_details: bool = True,
    expand_series: bool = True,
    replace_queue: bool = False,
    zlib_domain: str | None = None,
    token: str | None = None,
    delay: float = 0.35,
) -> dict:
    output_path.parent.mkdir(parents=True, exist_ok=True)
    existing = (
        {"subjects": []}
        if replace_queue or not output_path.is_file()
        else json.loads(output_path.read_text(encoding="utf-8"))
    )
    prev_by_id: dict[int, dict] = {item["bangumi_id"]: item for item in existing["subjects"]}
    saved_sess = json.loads(DEFAULT_ZLIB_SESSION.read_text(encoding="utf-8")) if DEFAULT_ZLIB_SESSION.is_file() else {}
    effective_domain = zlib_domain or os.environ.get("ZLIB_DOMAIN") or saved_sess.get("domain") or "https://z-library.sk"

    cat_tags = DEFAULT_CATEGORY_TAGS.get(category, [])
    if tags:
        if category == "all":
            tag_batches = [list(tags)]
        else:
            tag_batches = [list(tags) + [ct] for ct in cat_tags]
    else:
        tag_batches = [[t] for t in cat_tags] if cat_tags else [[]]

    collected: dict[int, dict] = {}
    for tag_filter in tag_batches:
        offset = 0
        limit = 30
        scan_cap = max_rank if max_rank and max_rank > 0 else 2000
        while len(collected) < top * 4 and offset < scan_cap:
            filt: dict = {
                "type": [1],
                "rating_count": [f">={min_rating_count}"],
                "nsfw": False,
            }
            if max_rank and max_rank > 0:
                filt["rank"] = [">=1", f"<={max_rank}"]
            if tag_filter:
                filt["tag"] = tag_filter
            body = {
                "keyword": "",
                "sort": sort,
                "filter": filt,
            }
            resp = _bgm_request(f"/search/subjects?limit={limit}&offset={offset}", payload=body, token=token)
            items = resp.get("data") or []
            if not items:
                break
            for subj in items:
                sid = subj["id"]
                subj_tags = {t.get("name", "") for t in (subj.get("tags") or [])[:8]}
                if category != "all" and not (subj_tags & {"小说", "轻小说", "文学", "日本文学", "推理", "SF"}):
                    if subj_tags & MANGA_EXCLUDE_TAGS:
                        continue
                if japanese_only and (subj_tags & NON_JAPANESE_TAGS):
                    continue
                collected[sid] = subj
            offset += len(items)
            if len(items) < limit:
                break
            time.sleep(delay)

    def sort_key(s):
        r = s.get("rating", {}).get("rank") or 0
        score = s.get("rating", {}).get("score") or 0.0
        total = s.get("rating", {}).get("total") or 0
        if sort == "score":
            return (-score, -total, r or 999999)
        if sort == "heat":
            return (-total, -score, r or 999999)
        return (r if r > 0 else 999999, -score, -total)

    ranked = sorted(collected.values(), key=sort_key)

    by_id: dict[int, dict] = {}
    for subj in ranked:
        if len(by_id) >= top:
            break
        sid = subj["id"]
        prev = prev_by_id.get(sid, {})
        if prev and prev.get("author") and prev.get("volumes") is not None and (not japanese_only or is_japanese_subject(prev)):
            prev["rank"] = subj.get("rating", {}).get("rank") or prev.get("rank")
            prev["score"] = subj.get("rating", {}).get("score") or prev.get("score")
            prev["zlib_search_url"] = prev.get("zlib_search_url") or build_zlib_search_url(effective_domain, prev.get("isbn") or prev.get("name", ""))
            by_id[sid] = prev
            continue
        detail = subj
        if fetch_details:
            try:
                detail = _bgm_request(f"/subjects/{sid}", token=token)
                time.sleep(delay)
            except Exception as exc:
                print(f"[Bangumi] 详情获取失败 id={sid}: {exc}", flush=True)
        infobox = detail.get("infobox") or []
        if japanese_only and not is_japanese_subject(detail, infobox):
            continue
        name = (detail.get("name") or "").strip()
        parsed_title = parse_title_and_volume(name)
        author = _extract_infobox_field(infobox, ("作者", "著", "原作"))
        isbn = _extract_infobox_field(infobox, ("ISBN", "isbn"))
        publisher = _extract_infobox_field(infobox, ("出版社", "连载杂志"))
        rating = detail.get("rating") or {}
        volumes = prev.get("volumes")
        is_series_subject = bool(detail.get("series")) or parsed_title["is_series"]
        if volumes is None:
            if expand_series and is_series_subject and fetch_details:
                volumes = fetch_bangumi_child_volumes(sid, name, token=token, delay=delay)
                for v in volumes:
                    v["zlib_search_url"] = build_zlib_search_url(effective_domain, v["name"])
            else:
                volumes = []
        by_id[sid] = {
            "bangumi_id": sid,
            "url": f"https://bgm.tv/subject/{sid}",
            "name": name,
            "name_cn": (detail.get("name_cn") or "").strip(),
            "base_title": parsed_title["base_title"],
            "volume_key": parsed_title["volume_key"],
            "is_series": bool(detail.get("series")) or (parsed_title["is_series"] and len(volumes) > 0),
            "rank": rating.get("rank") or 0,
            "score": rating.get("score") or 0.0,
            "rating_count": rating.get("total") or 0,
            "author": author,
            "isbn": isbn,
            "publisher": publisher,
            "tags": [t.get("name") for t in (detail.get("tags") or [])[:8]],
            "status": prev.get("status", "pending"),
            "epub_path": prev.get("epub_path"),
            "zlib_book_id": prev.get("zlib_book_id"),
            "zlib_hash": prev.get("zlib_hash"),
            "zlib_url": prev.get("zlib_url"),
            "zlib_direct_url": prev.get("zlib_direct_url"),
            "zlib_search_url": prev.get("zlib_search_url") or build_zlib_search_url(effective_domain, isbn or name),
            "zlib_title": prev.get("zlib_title"),
            "zlib_filesize": prev.get("zlib_filesize"),
            "volumes": volumes,
            "error": prev.get("error"),
        }

    ordered = sorted(
        by_id.values(),
        key=lambda x: (
            (x["rank"] if x["rank"] > 0 else 999999) if sort == "rank" else 0,
            -x["score"] if sort == "score" else 0.0,
            -x["rating_count"],
        ),
    )
    result = {"schema": "readux.bangumi-queue.v1", "category": category, "tags": tags or [], "subjects": ordered}
    output_path.write_text(json.dumps(result, ensure_ascii=False, indent=2), encoding="utf-8")
    print(f"[Bangumi] 已更新榜单队列：{len(ordered)} 本 -> {output_path}", flush=True)
    return result


def list_bangumi_tags(
    *,
    queue_path: Path,
    from_queue: bool = False,
    category: str = "novel",
    scan_top: int = 120,
    limit: int = 40,
    japanese_only: bool = True,
    token: str | None = None,
    delay: float = 0.25,
    fmt: str = "markdown",
) -> list[dict]:
    tag_stats: dict[str, dict] = {}
    if from_queue and queue_path.is_file():
        data = json.loads(queue_path.read_text(encoding="utf-8"))
        for subj in data.get("subjects", []):
            for t in subj.get("tags") or []:
                if not t:
                    continue
                entry = tag_stats.setdefault(t, {"tag": t, "count": 0, "examples": []})
                entry["count"] += 1
                if len(entry["examples"]) < 3:
                    entry["examples"].append(subj.get("name", ""))
    else:
        cat_tags = DEFAULT_CATEGORY_TAGS.get(category, [])
        tag_batches = [[t] for t in cat_tags] if cat_tags else [[]]
        seen_ids = set()
        for tag_filter in tag_batches:
            offset = 0
            per_page = 30
            while len(seen_ids) < scan_top and offset < scan_top * 2:
                filt: dict = {"type": [1], "rating_count": [">=15"], "nsfw": False}
                if tag_filter:
                    filt["tag"] = tag_filter
                resp = _bgm_request(
                    f"/search/subjects?limit={per_page}&offset={offset}",
                    payload={"keyword": "", "sort": "heat", "filter": filt},
                    token=token,
                )
                items = resp.get("data") or []
                if not items:
                    break
                for subj in items:
                    sid = subj["id"]
                    if sid in seen_ids:
                        continue
                    subj_tags = [t.get("name", "") for t in (subj.get("tags") or [])]
                    tag_set = set(subj_tags[:8])
                    if category != "all" and not (tag_set & {"小说", "轻小说", "文学", "日本文学", "推理", "SF"}):
                        if tag_set & MANGA_EXCLUDE_TAGS:
                            continue
                    if japanese_only and (tag_set & NON_JAPANESE_TAGS):
                        continue
                    seen_ids.add(sid)
                    for t in subj_tags[:10]:
                        if not t:
                            continue
                        entry = tag_stats.setdefault(t, {"tag": t, "count": 0, "examples": []})
                        entry["count"] += 1
                        if len(entry["examples"]) < 3:
                            entry["examples"].append(subj.get("name", ""))
                offset += len(items)
                if len(items) < per_page:
                    break
                time.sleep(delay)

    ranked_tags = sorted(tag_stats.values(), key=lambda x: (-x["count"], x["tag"]))[:limit]
    if fmt == "json":
        print(json.dumps(ranked_tags, ensure_ascii=False, indent=2), flush=True)
    else:
        lines = ["| 序号 | Tag | 出现次数 | 代表作品示例 |", "| ---: | --- | ---: | --- |"]
        for i, item in enumerate(ranked_tags, 1):
            lines.append(f"| {i} | `{item['tag']}` | {item['count']} | {' / '.join(item['examples'])} |")
        print("\n".join(lines), flush=True)
    return ranked_tags


# --- Z-Library EAPI 客户端（遵守速率限制，不绕过验证码/风控拦截） ---

class ZLibBlockedError(RuntimeError):
    """遇到 Cloudflare / CAPTCHA / 风控拦截时立即中止。"""


class ZLibClient:
    def __init__(self, domain: str, userid: str | None = None, userkey: str | None = None):
        self.base_url = domain if domain.startswith("http") else f"https://{domain}"
        self.base_url = self.base_url.rstrip("/")
        self.jar = http.cookiejar.CookieJar()
        self.opener = urllib.request.build_opener(urllib.request.HTTPCookieProcessor(self.jar))
        self.userid = userid
        self.userkey = userkey

    def _headers(self) -> dict[str, str]:
        headers = {
            "User-Agent": "Mozilla/5.0 (Windows NT 10.0; Win64; x64) ReadUX-Corpus/1.0",
            "Accept": "application/json",
        }
        if self.userid and self.userkey:
            headers["Cookie"] = f"remix_userid={self.userid}; remix_userkey={self.userkey}"
        return headers

    def _post_form(self, path: str, params: list[tuple[str, str]]) -> dict:
        body = urllib.parse.urlencode(params).encode("utf-8")
        headers = self._headers()
        headers["Content-Type"] = "application/x-www-form-urlencoded"
        req = urllib.request.Request(self.base_url + path, data=body, headers=headers, method="POST")
        return self._exec_json(req)

    def _get_json(self, path: str) -> dict:
        req = urllib.request.Request(self.base_url + path, headers=self._headers(), method="GET")
        return self._exec_json(req)

    def _exec_json(self, req: urllib.request.Request) -> dict:
        try:
            with self.opener.open(req, timeout=30) as resp:
                raw = resp.read().decode("utf-8", errors="replace")
        except urllib.error.HTTPError as exc:
            set_cookies = " ".join(exc.headers.get_all("Set-Cookie") or [])
            if exc.code == 307 and "__diamwall" in set_cookies:
                raise ZLibBlockedError(
                    "目标 Z-Lib 域名触发 DiamWall 反爬验证拦截（HTTP 307 / __diamwall），已中止自动请求；请使用下方 Z-Lib 搜索链接在浏览器中手动验证下载，或更换个人免拦截镜像域名"
                ) from exc
            if exc.code in (307, 308, 403, 429, 503):
                raise ZLibBlockedError(f"HTTP {exc.code} 重定向/拦截或限流，停止自动请求") from exc
            raise
        if raw.lstrip().startswith("<"):
            raise ZLibBlockedError("返回 HTML 页面（可能触发 Cloudflare / DiamWall 或人机验证），停止自动请求")
        data = json.loads(raw)
        if data.get("success") == 0 and "captcha" in json.dumps(data, ensure_ascii=False).lower():
            raise ZLibBlockedError("检测到验证码要求，停止自动请求")
        return data

    def login(self, email: str, password: str):
        data = self._post_form("/eapi/user/login", [("email", email), ("password", password)])
        user = data.get("user") or {}
        self.userid = str(user.get("id") or "")
        self.userkey = str(user.get("remix_userkey") or "")
        if not (self.userid and self.userkey):
            raise RuntimeError(f"Z-Library 登录未返回凭据：{data}")

    def search_epub(self, query: str, limit: int = 10) -> list[dict]:
        params = [
            ("message", query),
            ("page", "1"),
            ("limit", str(limit)),
            ("languages[]", "japanese"),
            ("extensions[]", "epub"),
        ]
        data = self._post_form("/eapi/book/search", params)
        return data.get("books") or []

    def resolve_direct_link(self, book_id: str | int, book_hash: str) -> str | None:
        data = self._get_json(f"/eapi/book/{book_id}/{book_hash}/file")
        file_info = data.get("file") or {}
        return file_info.get("downloadLink")

    def download_book(self, book_id: str | int, book_hash: str, dest: Path) -> tuple[Path, str]:
        download_link = self.resolve_direct_link(book_id, book_hash)
        if not download_link:
            raise RuntimeError(f"未返回下载直链：book_id={book_id}")
        req = urllib.request.Request(download_link, headers=self._headers())
        with self.opener.open(req, timeout=60) as resp:
            content = resp.read()
        if not content.startswith(b"PK"):
            raise ZLibBlockedError("下载内容不是有效的 EPUB/ZIP 文件，可能被限制")
        dest.parent.mkdir(parents=True, exist_ok=True)
        dest.write_bytes(content)
        return dest, download_link


def _norm_title(s: str) -> str:
    s = unicodedata.normalize("NFKC", s or "")
    return re.sub(r"[\s　・：:（）()「」『』\[\]【】<>〈〉\-—~!！?？、。,.“”\"'‘’]+", "", s).lower()


def score_candidate(subject: dict, candidate_title: str, candidate_author: str) -> float:
    target_parsed = parse_title_and_volume(subject.get("name") or subject.get("name_cn") or "")
    cand_parsed = parse_title_and_volume(candidate_title)

    t_base = _norm_title(target_parsed["base_title"])
    c_base = _norm_title(cand_parsed["base_title"])
    if not t_base or not c_base:
        return 0.0

    # 分卷冲突校验：若目标指定了具体卷号，拒绝匹配到不同卷号
    t_vol = target_parsed["volume_key"]
    c_vol = cand_parsed["volume_key"]
    if t_vol is not None:
        if c_vol is not None and c_vol != t_vol:
            return 0.0
        if c_vol is None and not cand_parsed["is_omnibus"]:
            # 目标有明确卷号，候选既无卷号也非合本，仅在标题几乎完全一致时保留低分
            pass

    ratio = SequenceMatcher(None, t_base, c_base).ratio()
    if t_base in c_base or c_base in t_base:
        len_ratio = min(len(t_base), len(c_base)) / max(len(t_base), len(c_base))
        ratio = max(ratio, 0.58 + 0.35 * len_ratio)

    if t_vol is not None and c_vol == t_vol:
        ratio += 0.18
    elif t_vol is not None and cand_parsed["is_omnibus"]:
        ratio -= 0.05

    subj_author = _norm_title(subject.get("author") or "")
    cand_auth = _norm_title(candidate_author)
    if subj_author and cand_auth and (subj_author in cand_auth or cand_auth in subj_author):
        ratio += 0.12
    return ratio


def format_bangumi_queue(subjects: list[dict], fmt: str = "markdown", limit: int | None = None) -> str:
    rows = subjects[:limit] if limit else subjects
    if fmt == "json":
        return json.dumps(rows, ensure_ascii=False, indent=2)
    if fmt == "table":
        lines = [f"{'Rank':>5}  {'Score':>5}  {'原书名':<24}  {'卷/系列':<8}  {'状态':<14}  {'Bangumi / Z-Lib 链接'}"]
        lines.append("-" * 120)
        for s in rows:
            bgm_url = s.get("url") or f"https://bgm.tv/subject/{s['bangumi_id']}"
            z_url = s.get("zlib_direct_url") or s.get("zlib_url") or s.get("zlib_search_url") or "-"
            vol_info = f"系列({len(s.get('volumes') or [])}卷)" if s.get("is_series") else (s.get("volume_key") or "单卷")
            lines.append(
                f"{s.get('rank', 0):>5}  {s.get('score', 0):>5.1f}  {(s.get('name') or '')[:24]:<24}  {vol_info:<8}  {s.get('status', 'pending'):<14}  {bgm_url} | {z_url}"
            )
        return "\n".join(lines)
    lines = [
        "| 排名 | 评分 | 原书名 | 卷/系列 | 作者 | ISBN | 状态 | 链接（Bangumi / Z-Lib） |",
        "| ---: | ---: | --- | --- | --- | --- | --- | --- |",
    ]
    for s in rows:
        bgm_url = s.get("url") or f"https://bgm.tv/subject/{s['bangumi_id']}"
        vols = s.get("volumes") or []
        vol_info = f"系列({len(vols)}卷)" if s.get("is_series") else (f"v.{s['volume_key']}" if s.get("volume_key") else "单卷")
        links = [f"[Bangumi]({bgm_url})"]
        if s.get("zlib_url"):
            links.append(f"[Z-Lib 详情]({s['zlib_url']})")
        if s.get("zlib_direct_url"):
            links.append(f"[Z-Lib 直链]({s['zlib_direct_url']})")
        elif s.get("zlib_search_url"):
            links.append(f"[Z-Lib 搜索]({s['zlib_search_url']})")
        lines.append(
            f"| {s.get('rank', 0)} | {s.get('score', 0):.1f} | {s.get('name', '')} | {vol_info} | {s.get('author', '')} | {s.get('isbn', '')} | {s.get('status', 'pending')} | {' / '.join(links)} |"
        )
        for v in vols[:6]:
            v_links = [f"[Bangumi]({v['url']})"]
            if v.get("zlib_url"):
                v_links.append(f"[Z-Lib 详情]({v['zlib_url']})")
            if v.get("zlib_direct_url"):
                v_links.append(f"[Z-Lib 直链]({v['zlib_direct_url']})")
            elif v.get("zlib_search_url"):
                v_links.append(f"[Z-Lib 搜索]({v['zlib_search_url']})")
            v_label = f"└─ {v['name']}"
            lines.append(
                f"| | | {v_label} | {v.get('volume_key') or v.get('relation', '分卷')} | | | {v.get('status', 'pending')} | {' / '.join(v_links)} |"
            )
    return "\n".join(lines)


def save_zlib_session(session_path: Path, domain: str, userid: str, userkey: str):
    session_path.parent.mkdir(parents=True, exist_ok=True)
    payload = {
        "domain": domain,
        "remix_userid": userid,
        "remix_userkey": userkey,
        "saved_at": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
    }
    session_path.write_text(json.dumps(payload, ensure_ascii=False, indent=2), encoding="utf-8")


def resolve_zlib_client(domain: str | None, session_path: Path) -> tuple[ZLibClient, str]:
    saved = json.loads(session_path.read_text(encoding="utf-8")) if session_path.is_file() else {}
    resolved_domain = domain or os.environ.get("ZLIB_DOMAIN") or saved.get("domain") or ""
    if not resolved_domain:
        raise RuntimeError("请先运行 zlib-login 登录并保存域名，或设置 ZLIB_DOMAIN 环境变量")
    userid = os.environ.get("ZLIB_REMIX_USERID") or saved.get("remix_userid")
    userkey = os.environ.get("ZLIB_REMIX_USERKEY") or saved.get("remix_userkey")
    client = ZLibClient(resolved_domain, userid=userid, userkey=userkey)
    if not (userid and userkey):
        email = os.environ.get("ZLIB_EMAIL")
        password = os.environ.get("ZLIB_PASSWORD")
        if not (email and password):
            raise RuntimeError("Z-Library 需要登录凭据：请先运行 zlib-login，或设置 ZLIB_REMIX_USERID/ZLIB_REMIX_USERKEY 或 ZLIB_EMAIL/ZLIB_PASSWORD")
        client.login(email, password)
        save_zlib_session(session_path, resolved_domain, client.userid, client.userkey)
    return client, resolved_domain


def zlib_login_cmd(
    session_path: Path,
    *,
    domain: str | None,
    email: str | None,
    password: str | None,
    userid: str | None,
    userkey: str | None,
) -> dict:
    resolved_domain = domain or os.environ.get("ZLIB_DOMAIN") or input("请输入你的 Z-Library 域名（如 singlelogin.se 或个人镜像域名）: ").strip()
    if not resolved_domain:
        raise RuntimeError("Z-Library 域名不能为空")
    if userid and userkey:
        client = ZLibClient(resolved_domain, userid=userid, userkey=userkey)
        profile = client._get_json("/eapi/user/profile")
        if profile.get("success") == 0:
            raise RuntimeError(f"Cookie 登录校验失败：{profile}")
    else:
        resolved_email = email or os.environ.get("ZLIB_EMAIL") or input("Z-Library 邮箱: ").strip()
        resolved_password = password or os.environ.get("ZLIB_PASSWORD") or getpass("Z-Library 密码: ")
        client = ZLibClient(resolved_domain)
        client.login(resolved_email, resolved_password)
        profile = {"user": {"email": resolved_email, "id": client.userid}}
    save_zlib_session(session_path, resolved_domain, client.userid, client.userkey)
    user = profile.get("user") or {}
    result = {
        "logged_in": True,
        "domain": resolved_domain,
        "remix_userid": client.userid,
        "downloads_left": user.get("downloads_left"),
        "session_path": str(session_path),
    }
    print(json.dumps(result, ensure_ascii=False, indent=2), flush=True)
    return result


def _find_best_zlib_match(client: ZLibClient, target: dict, delay: float) -> tuple[dict | None, float, list[dict]]:
    queries = [q for q in (target.get("isbn"), target.get("name")) if q]
    all_books: list[dict] = []
    best = None
    best_score = 0.0
    for q in queries:
        limit = 25 if target.get("is_series") else 10
        books = client.search_epub(q, limit=limit)
        time.sleep(delay)
        all_books.extend(books)
        for b in books:
            sc = score_candidate(target, b.get("title", ""), b.get("author", ""))
            if sc > best_score:
                best_score = sc
                best = b
        if best_score >= 0.85 and not target.get("is_series"):
            break
    return best, best_score, all_books


def _apply_zlib_match(client: ZLibClient, item: dict, book: dict, resolve_direct: bool):
    href = book.get("href") or f"/book/{book['id']}/{book['hash']}"
    z_url = href if href.startswith("http") else f"{client.base_url}{href}"
    item["zlib_book_id"] = str(book["id"])
    item["zlib_hash"] = book["hash"]
    item["zlib_url"] = z_url
    item["zlib_title"] = book.get("title", "")
    item["zlib_filesize"] = book.get("filesizeString", "")
    if resolve_direct:
        item["zlib_direct_url"] = client.resolve_direct_link(book["id"], book["hash"])
    if item.get("status") in ("pending", "not_found", "failed", "manual_required"):
        item["status"] = "matched_zlib"
    item["error"] = None


def search_zlib_queue(
    queue_path: Path,
    *,
    domain: str | None,
    session_path: Path,
    delay: float = 2.0,
    limit: int | None = None,
    resolve_direct: bool = False,
    fmt: str = "markdown",
) -> dict:
    queue = json.loads(queue_path.read_text(encoding="utf-8"))
    client, _ = resolve_zlib_client(domain, session_path)
    checked = 0
    matched = 0
    blocked = False
    for subj in queue["subjects"]:
        if limit and checked >= limit:
            break
        vols = subj.get("volumes") or []
        try:
            if vols:
                for v in vols:
                    if limit and checked >= limit:
                        break
                    if v.get("zlib_url") and v.get("zlib_book_id") and v.get("zlib_hash"):
                        if resolve_direct and not v.get("zlib_direct_url"):
                            v["zlib_direct_url"] = client.resolve_direct_link(v["zlib_book_id"], v["zlib_hash"])
                        continue
                    checked += 1
                    best, best_score, _ = _find_best_zlib_match(client, {**v, "author": subj.get("author", "")}, delay)
                    if best and best_score >= 0.65:
                        _apply_zlib_match(client, v, best, resolve_direct)
                        matched += 1
                    else:
                        v["status"] = "not_found"
                if any(v.get("status") == "matched_zlib" for v in vols):
                    subj["status"] = "matched_zlib"
                continue

            if subj.get("zlib_url") and subj.get("zlib_book_id") and subj.get("zlib_hash"):
                if resolve_direct and not subj.get("zlib_direct_url"):
                    subj["zlib_direct_url"] = client.resolve_direct_link(subj["zlib_book_id"], subj["zlib_hash"])
                continue
            checked += 1
            best, best_score, all_books = _find_best_zlib_match(client, subj, delay)
            if subj.get("is_series") and all_books:
                discovered = []
                seen_ids = set()
                for b in all_books:
                    if score_candidate(subj, b.get("title", ""), b.get("author", "")) < 0.68:
                        continue
                    bid = str(b["id"])
                    if bid in seen_ids:
                        continue
                    seen_ids.add(bid)
                    vp = parse_title_and_volume(b.get("title", ""))
                    v_item = {
                        "bangumi_id": None,
                        "url": subj.get("url"),
                        "name": b.get("title", ""),
                        "name_cn": "",
                        "relation": "Z-Lib分卷",
                        "volume_key": vp["volume_key"],
                        "is_omnibus": vp["is_omnibus"],
                        "status": "matched_zlib",
                        "epub_path": None,
                        "zlib_book_id": None,
                        "zlib_hash": None,
                        "zlib_url": None,
                        "zlib_direct_url": None,
                        "zlib_search_url": build_zlib_search_url(client.base_url, b.get("title", "")),
                        "zlib_title": None,
                        "zlib_filesize": None,
                        "error": None,
                    }
                    _apply_zlib_match(client, v_item, b, resolve_direct)
                    discovered.append(v_item)
                if discovered:
                    discovered.sort(key=lambda x: volume_sort_key(x.get("volume_key")))
                    subj["volumes"] = discovered
                    subj["status"] = "matched_zlib"
                    matched += len(discovered)
                    continue

            if not best or best_score < 0.65:
                subj["status"] = "not_found"
                continue
            _apply_zlib_match(client, subj, best, resolve_direct)
            matched += 1
        except ZLibBlockedError as exc:
            subj["status"] = "manual_required"
            subj["error"] = str(exc)
            blocked = True
            print(f"[Z-Lib] 触发拦截保护，立即中止自动请求：{exc}", flush=True)
            break
        except Exception as exc:
            subj["error"] = str(exc)
            print(f"[Z-Lib] 检索异常 {subj.get('name')}: {exc}", flush=True)
    queue_path.write_text(json.dumps(queue, ensure_ascii=False, indent=2), encoding="utf-8")
    print(format_bangumi_queue(queue["subjects"], fmt=fmt, limit=limit), flush=True)
    return {"checked": checked, "matched": matched, "blocked": blocked, "queue": str(queue_path)}


def fetch_from_zlib(
    queue_path: Path,
    epub_dir: Path,
    *,
    domain: str | None,
    session_path: Path = DEFAULT_ZLIB_SESSION,
    delay: float = 3.0,
    max_downloads: int = 10,
) -> dict:
    queue = json.loads(queue_path.read_text(encoding="utf-8"))
    client, _ = resolve_zlib_client(domain, session_path)

    downloaded = 0
    blocked = False

    def download_target(target: dict, prefix: str):
        nonlocal downloaded
        bid = target.get("zlib_book_id")
        bhash = target.get("zlib_hash")
        if not (bid and bhash):
            best, best_score, _ = _find_best_zlib_match(client, target, delay)
            if not best or best_score < 0.65:
                target["status"] = "not_found"
                return
            _apply_zlib_match(client, target, best, False)
            bid = target["zlib_book_id"]
            bhash = target["zlib_hash"]
        safe = re.sub(r'[\\/:*?"<>|\s]+', "_", target["name"])[:48]
        dest = epub_dir / f"{prefix}_{safe}.epub"
        _, direct_url = client.download_book(bid, bhash, dest)
        target["status"] = "downloaded"
        target["epub_path"] = str(dest)
        target["zlib_direct_url"] = direct_url
        target["error"] = None
        downloaded += 1
        print(f"[Z-Lib] 已下载 {target['name']} -> {dest.name}", flush=True)
        time.sleep(delay)

    for subj in queue["subjects"]:
        if downloaded >= max_downloads:
            break
        vols = subj.get("volumes") or []
        try:
            if vols:
                for idx, v in enumerate(vols):
                    if downloaded >= max_downloads:
                        break
                    if v.get("status") == "downloaded" and v.get("epub_path") and Path(v["epub_path"]).is_file():
                        continue
                    prefix = f"bgm_{subj['bangumi_id']}_v{v.get('volume_key') or idx + 1}"
                    download_target({**v, "author": subj.get("author", "")}, prefix)
                if any(v.get("status") == "downloaded" for v in vols):
                    subj["status"] = "downloaded"
            else:
                if subj.get("status") == "downloaded" and subj.get("epub_path") and Path(subj["epub_path"]).is_file():
                    continue
                download_target(subj, f"bgm_{subj['bangumi_id']}")
        except ZLibBlockedError as exc:
            subj["status"] = "manual_required"
            subj["error"] = str(exc)
            blocked = True
            print(f"[Z-Lib] 触发拦截保护，立即中止自动请求：{exc}", flush=True)
            break
        except Exception as exc:
            subj["status"] = "failed"
            subj["error"] = str(exc)
            print(f"[Z-Lib] 跳过 {subj['name']}: {exc}", flush=True)

    queue_path.write_text(json.dumps(queue, ensure_ascii=False, indent=2), encoding="utf-8")
    return {"downloaded": downloaded, "blocked": blocked, "queue": str(queue_path)}


def _read_epub_meta(epub_path: Path) -> dict:
    fallback = {"title": epub_path.stem, "author": "", "isbn": "", "language": ""}
    try:
        with zipfile.ZipFile(epub_path) as zf:
            container = ET.fromstring(zf.read("META-INF/container.xml"))
            rootfile = container.find(".//{*}rootfile")
            if rootfile is None:
                return fallback
            opf_path = rootfile.attrib["full-path"]
            opf = ET.fromstring(zf.read(opf_path))
            title_el = opf.find(".//{http://purl.org/dc/elements/1.1/}title")
            creator_el = opf.find(".//{http://purl.org/dc/elements/1.1/}creator")
            lang_el = opf.find(".//{http://purl.org/dc/elements/1.1/}language")
            isbn = ""
            for ident in opf.findall(".//{http://purl.org/dc/elements/1.1/}identifier"):
                digits = re.sub(r"[^0-9Xx]", "", (ident.text or ""))
                if len(digits) in (10, 13) and (digits.startswith("978") or digits.startswith("979") or len(digits) == 10):
                    isbn = digits.upper()
                    break
            title = (title_el.text or "").strip() if title_el is not None else epub_path.stem
            author = (creator_el.text or "").strip() if creator_el is not None else ""
            language = (lang_el.text or "").strip() if lang_el is not None else ""
            return {"title": title or epub_path.stem, "author": author, "isbn": isbn, "language": language}
    except Exception:
        return fallback


def _bangumi_legacy_search(keyword: str, token: str | None = None) -> list[dict]:
    url = "https://api.bgm.tv/search/subject/" + urllib.parse.quote(keyword, safe="") + "?type=1&responseGroup=small&max_results=12"
    headers = {"User-Agent": BANGUMI_USER_AGENT, "Accept": "application/json"}
    if token:
        headers["Authorization"] = f"Bearer {token}"
    req = urllib.request.Request(url, headers=headers)
    with urllib.request.urlopen(req, timeout=20) as resp:
        data = json.loads(resp.read().decode("utf-8"))
    return data.get("list") or []


def _match_book_to_bangumi(
    title: str,
    author: str,
    isbn: str,
    *,
    search_cache: dict[str, list[dict]],
    detail_cache: dict[int, dict],
    children_cache: dict[int, list[dict]],
    token: str | None = None,
    delay: float = 0.25,
) -> dict | None:
    """将单本书/分卷反向匹配到 Bangumi 条目及所属系列评分/Tag（结合 legacy 与 v0 搜索，并区分原作小说与漫画改编）。"""
    parsed = parse_title_and_volume(title)
    base_title = parsed["base_title"]
    vol_key = parsed["volume_key"]

    queries = []
    if isbn:
        queries.append(isbn)
    if parsed["full_base"] and parsed["full_base"] not in queries:
        queries.append(parsed["full_base"])
    if base_title and base_title not in queries:
        queries.append(base_title)
    if title and title not in queries:
        queries.append(title)

    candidates: dict[int, dict] = {}
    for q in queries:
        if q not in search_cache:
            merged: dict[int, dict] = {}
            try:
                for item in _bangumi_legacy_search(q, token=token):
                    merged[item["id"]] = item
                time.sleep(delay)
            except Exception:
                pass
            try:
                resp = _bgm_request(
                    "/search/subjects?limit=10&offset=0",
                    payload={"keyword": q, "sort": "match", "filter": {"type": [1], "nsfw": False}},
                    token=token,
                )
                for item in resp.get("data") or []:
                    merged.setdefault(item["id"], item)
                time.sleep(delay)
            except Exception:
                pass
            search_cache[q] = list(merged.values())
        for item in search_cache[q]:
            candidates[item["id"]] = item
        if isbn and q == isbn and candidates:
            break

    if not candidates:
        return None

    scored_candidates: list[tuple[float, dict]] = []
    for item in candidates.values():
        sc = score_candidate({"name": item.get("name", ""), "author": ""}, parsed["full_base"] if vol_key else title, author)
        sc_raw = score_candidate({"name": item.get("name", ""), "author": ""}, title, author)
        sc = max(sc, sc_raw)
        if not parsed["is_series"]:
            series_sc = score_candidate({"name": item.get("name", ""), "author": ""}, base_title, author)
            if series_sc > sc and parse_title_and_volume(item.get("name", ""))["is_series"]:
                sc = series_sc - 0.03
        if sc >= 0.62:
            scored_candidates.append((sc, item))

    if not scored_candidates:
        return None

    scored_candidates.sort(key=lambda pair: pair[0], reverse=True)
    top_candidates = scored_candidates[:4]

    best_detail = None
    best_final_score = -1.0
    best_base_score = 0.0

    for sc, item in top_candidates:
        sid = item["id"]
        if sid not in detail_cache:
            try:
                detail_cache[sid] = _bgm_request(f"/subjects/{sid}", token=token)
                time.sleep(delay)
            except Exception:
                detail_cache[sid] = item
        detail = detail_cache[sid]
        infobox = detail.get("infobox") or []
        bgm_author = _extract_infobox_field(infobox, ("作者", "著", "原作", "作画"))
        bgm_isbn = _extract_infobox_field(infobox, ("ISBN", "isbn")).replace("-", "")
        bgm_tags = {t.get("name") for t in (detail.get("tags") or [])[:10] if t.get("name")}
        platform = (detail.get("platform") or "").strip()

        final = sc
        if isbn and bgm_isbn and isbn == bgm_isbn:
            final += 0.50
        if author and bgm_author:
            n_auth = _norm_title(author)
            n_bgm = _norm_title(bgm_author)
            if n_auth in n_bgm or n_bgm in n_auth:
                final += 0.25
        # EPUB 小说优先选择小说/轻小说条目，避免同标题的漫画改编抢占
        if platform in ("小说", "轻小说") or (bgm_tags & {"小说", "轻小说", "日本文学"}):
            final += 0.15
        elif platform == "漫画" or ("漫画" in bgm_tags and not (bgm_tags & {"小说", "轻小说"})):
            final -= 0.20

        if final > best_final_score:
            best_final_score = final
            best_base_score = sc
            best_detail = detail

    detail = best_detail
    sid = detail["id"]
    infobox = detail.get("infobox") or []
    bgm_author = _extract_infobox_field(infobox, ("作者", "著", "原作"))
    bgm_isbn = _extract_infobox_field(infobox, ("ISBN", "isbn"))
    bgm_tags = [t.get("name") for t in (detail.get("tags") or [])[:10] if t.get("name")]
    rating = detail.get("rating") or {}

    matched_vol = None
    if vol_key and (detail.get("series") or parse_title_and_volume(detail.get("name", ""))["is_series"]):
        if sid not in children_cache:
            children_cache[sid] = fetch_bangumi_child_volumes(sid, detail.get("name", ""), token=token, delay=delay)
        for child in children_cache[sid]:
            if child.get("volume_key") == vol_key:
                matched_vol = child
                break

    return {
        "bangumi_id": (matched_vol or {}).get("bangumi_id") or sid,
        "series_bangumi_id": sid if matched_vol else None,
        "url": (matched_vol or {}).get("url") or f"https://bgm.tv/subject/{sid}",
        "series_url": f"https://bgm.tv/subject/{sid}",
        "name": (matched_vol or {}).get("name") or detail.get("name") or "",
        "name_cn": (matched_vol or {}).get("name_cn") or detail.get("name_cn") or "",
        "series_name": detail.get("name") or "",
        "author": bgm_author or author,
        "isbn": bgm_isbn or isbn,
        "rank": rating.get("rank") or 0,
        "score": rating.get("score") or 0.0,
        "rating_count": rating.get("total") or 0,
        "tags": bgm_tags,
        "match_score": round(best_base_score, 3),
        "volume_key": vol_key,
    }


def _clean_filename_title(stem: str) -> str:
    # 处理 Anna's Archive (`书名 (文库) -- 作者 -- ...`) 与 Z-Library (`书名 (作者) (z-library.sk...)`) 文件名
    head = stem.split(" -- ", 1)[0].strip()
    head = re.sub(r"\s*\((?:z-library|Z-Library|1lib|z-lib)[^)]*\)", "", head)
    head = IMPRINT_RE.sub("", head).strip()
    head = LEADING_AUTHOR_BRACKET_RE.sub("", head).strip()
    head = re.sub(r"【[^】]{1,20}】\s*$", "", head).strip()
    # 移除末尾单纯作者括号（若前面已有书名）
    head = re.sub(r"\s*\([^()]{1,24}\)\s*$", "", head).strip()
    return head or stem


def scan_epubs_to_bangumi(
    inbox_dir: Path,
    output_path: Path,
    *,
    tags_filter: list[str] | None = None,
    min_score: float = 0.0,
    japanese_only: bool = True,
    dedup_bangumi: bool = True,
    refresh: bool = False,
    exclude_dirs: tuple[str, ...] = ("deprecated", "_deprecated", ".git"),
    fmt: str = "markdown",
    token: str | None = None,
) -> dict:
    """反向工作流：先扫描本地 EPUB，再批量匹配 Bangumi 评分、排名与 Tag（默认复用已匹配条目）。"""
    epubs = sorted(
        p
        for p in inbox_dir.rglob("*.epub")
        if not any(part.lower() in exclude_dirs for part in p.relative_to(inbox_dir).parts[:-1])
    )
    existing_by_path: dict[str, dict] = {}
    known_duplicates: set[str] = set()
    if not refresh and output_path.is_file():
        try:
            prev = json.loads(output_path.read_text(encoding="utf-8"))
            for item in prev.get("subjects", []):
                if item.get("epub_path") and item.get("status") == "matched_bangumi" and item.get("bangumi_id"):
                    existing_by_path[str(Path(item["epub_path"]).resolve())] = item
            for dup_path in prev.get("known_duplicate_paths", []):
                known_duplicates.add(str(Path(dup_path).resolve()))
        except Exception:
            pass

    search_cache: dict[str, list[dict]] = {}
    detail_cache: dict[int, dict] = {}
    children_cache: dict[int, list[dict]] = {}

    records = []
    skipped_non_ja = 0
    reused_matched = 0
    for p in epubs:
        resolved_key = str(p.resolve())
        if resolved_key in known_duplicates:
            continue
        cached_rec = existing_by_path.get(resolved_key)
        if cached_rec is not None:
            reused_matched += 1
            rec = dict(cached_rec)
            if tags_filter and not set(tags_filter).issubset(set(rec.get("tags") or [])):
                continue
            if min_score > 0 and (rec.get("score") or 0.0) < min_score:
                continue
            records.append(rec)
            continue

        meta = _read_epub_meta(p)
        lang = (meta["language"] or "").lower()
        if japanese_only:
            if lang and not (lang.startswith("ja") or lang.startswith("jp")):
                skipped_non_ja += 1
                continue
            if not lang and not KANA_RE.search(meta["title"]) and not KANA_RE.search(p.stem):
                skipped_non_ja += 1
                continue
        parsed = parse_title_and_volume(meta["title"])
        stem_title = _clean_filename_title(p.stem)
        bgm = _match_book_to_bangumi(
            meta["title"],
            meta["author"],
            meta["isbn"],
            search_cache=search_cache,
            detail_cache=detail_cache,
            children_cache=children_cache,
            token=token,
        )
        if stem_title and _norm_title(stem_title) != _norm_title(meta["title"]):
            bgm_stem = _match_book_to_bangumi(
                stem_title,
                meta["author"],
                meta["isbn"],
                search_cache=search_cache,
                detail_cache=detail_cache,
                children_cache=children_cache,
                token=token,
            )
            if bgm_stem and (not bgm or bgm_stem["match_score"] > bgm["match_score"]):
                bgm = bgm_stem
                parsed = parse_title_and_volume(stem_title)
        if tags_filter:
            bgm_tags = set((bgm or {}).get("tags") or [])
            if not set(tags_filter).issubset(bgm_tags):
                continue
        if min_score > 0 and ((bgm or {}).get("score") or 0.0) < min_score:
            continue
        records.append({
            "epub_path": str(p),
            "file_name": p.name,
            "file_size": p.stat().st_size,
            "epub_title": meta["title"],
            "epub_author": meta["author"],
            "epub_isbn": meta["isbn"],
            "epub_language": meta["language"],
            "base_title": parsed["base_title"],
            "volume_key": parsed["volume_key"],
            "status": "matched_bangumi" if bgm else "unmatched",
            "bangumi_id": (bgm or {}).get("bangumi_id"),
            "url": (bgm or {}).get("url"),
            "series_url": (bgm or {}).get("series_url"),
            "name": (bgm or {}).get("name") or meta["title"],
            "author": (bgm or {}).get("author") or meta["author"],
            "isbn": (bgm or {}).get("isbn") or meta["isbn"],
            "rank": (bgm or {}).get("rank") or 0,
            "score": (bgm or {}).get("score") or 0.0,
            "rating_count": (bgm or {}).get("rating_count") or 0,
            "tags": (bgm or {}).get("tags") or [],
            "match_score": (bgm or {}).get("match_score") or 0.0,
        })

    if dedup_bangumi:
        deduped = []
        seen_bgm: dict[int, int] = {}
        for rec in records:
            bid = rec.get("bangumi_id")
            if not bid:
                deduped.append(rec)
                continue
            if bid in seen_bgm:
                prev_idx = seen_bgm[bid]
                if (bool(rec.get("epub_isbn")), rec.get("file_size", 0)) > (bool(deduped[prev_idx].get("epub_isbn")), deduped[prev_idx].get("file_size", 0)):
                    known_duplicates.add(str(Path(deduped[prev_idx]["epub_path"]).resolve()))
                    deduped[prev_idx] = rec
                else:
                    known_duplicates.add(str(Path(rec["epub_path"]).resolve()))
            else:
                seen_bgm[bid] = len(deduped)
                deduped.append(rec)
        records = deduped

    records.sort(key=lambda r: (r["rank"] if r["rank"] > 0 else 999999, -r["score"], r["file_name"]))
    output_path.parent.mkdir(parents=True, exist_ok=True)
    payload = {
        "schema": "readux.epub-bangumi-scan.v1",
        "inbox": str(inbox_dir),
        "known_duplicate_paths": sorted(known_duplicates),
        "subjects": records,
    }
    output_path.write_text(json.dumps(payload, ensure_ascii=False, indent=2), encoding="utf-8")

    if fmt == "json":
        print(json.dumps(records, ensure_ascii=False, indent=2), flush=True)
    else:
        lines = [
            "| 本地 EPUB | 识别书名 | 卷 | Bangumi 排名 | 评分 | Tag | 链接 |",
            "| --- | --- | --- | ---: | ---: | --- | --- |",
        ]
        for r in records:
            bgm_link = f"[Bangumi]({r['url']})" if r.get("url") else "未匹配"
            tags_str = ", ".join((r.get("tags") or [])[:4])
            lines.append(
                f"| `{r['file_name']}` | {r['name']} | {r.get('volume_key') or '-'} | {r['rank'] or '-'} | {r['score']:.1f} | {tags_str} | {bgm_link} |"
            )
        print("\n".join(lines), flush=True)
    return {
        "scanned": len(epubs),
        "reused_matched": reused_matched,
        "skipped_non_japanese": skipped_non_ja,
        "kept": len(records),
        "output": str(output_path),
    }


def discover_zlib_to_bangumi(
    query: str,
    output_path: Path,
    *,
    domain: str | None,
    session_path: Path,
    limit: int = 30,
    tags_filter: list[str] | None = None,
    min_score: float = 0.0,
    resolve_direct: bool = False,
    fmt: str = "markdown",
    token: str | None = None,
) -> dict:
    """用单次 Z-Lib 搜索获取候选 EPUB，再无限额批量匹配 Bangumi 评分与 Tag。"""
    client, _ = resolve_zlib_client(domain, session_path)
    books = client.search_epub(query, limit=limit)
    search_cache: dict[str, list[dict]] = {}
    detail_cache: dict[int, dict] = {}
    children_cache: dict[int, list[dict]] = {}

    records = []
    for b in books:
        title = b.get("title", "")
        author = b.get("author", "")
        isbn = str(b.get("isbn") or "")
        bgm = _match_book_to_bangumi(
            title,
            author,
            isbn,
            search_cache=search_cache,
            detail_cache=detail_cache,
            children_cache=children_cache,
            token=token,
        )
        if tags_filter and not set(tags_filter).issubset(set((bgm or {}).get("tags") or [])):
            continue
        if min_score > 0 and ((bgm or {}).get("score") or 0.0) < min_score:
            continue
        href = b.get("href") or f"/book/{b['id']}/{b['hash']}"
        z_url = href if href.startswith("http") else f"{client.base_url}{href}"
        direct_url = client.resolve_direct_link(b["id"], b["hash"]) if resolve_direct else None
        records.append({
            "bangumi_id": (bgm or {}).get("bangumi_id"),
            "url": (bgm or {}).get("url"),
            "name": (bgm or {}).get("name") or title,
            "zlib_book_id": str(b["id"]),
            "zlib_hash": b["hash"],
            "zlib_title": title,
            "zlib_url": z_url,
            "zlib_direct_url": direct_url,
            "zlib_filesize": b.get("filesizeString", ""),
            "author": (bgm or {}).get("author") or author,
            "isbn": (bgm or {}).get("isbn") or isbn,
            "rank": (bgm or {}).get("rank") or 0,
            "score": (bgm or {}).get("score") or 0.0,
            "tags": (bgm or {}).get("tags") or [],
            "volume_key": parse_title_and_volume(title)["volume_key"],
            "status": "matched_zlib",
        })

    records.sort(key=lambda r: (r["rank"] if r["rank"] > 0 else 999999, -r["score"]))
    output_path.parent.mkdir(parents=True, exist_ok=True)
    output_path.write_text(json.dumps({"schema": "readux.zlib-bangumi-discover.v1", "query": query, "subjects": records}, ensure_ascii=False, indent=2), encoding="utf-8")
    print(format_bangumi_queue(records, fmt=fmt), flush=True)
    return {"zlib_candidates": len(books), "kept": len(records), "output": str(output_path)}


def match_inbox_epubs(queue_path: Path, inbox_dir: Path) -> dict:
    queue = json.loads(queue_path.read_text(encoding="utf-8"))
    epubs = sorted(inbox_dir.rglob("*.epub"))
    metas = []
    for p in epubs:
        m = _read_epub_meta(p)
        metas.append((p, m["title"], m["author"]))
    matched = 0
    for subj in queue["subjects"]:
        vols = subj.get("volumes") or []
        if vols:
            for v in vols:
                if v.get("epub_path") and Path(v["epub_path"]).is_file():
                    continue
                target = {**v, "author": subj.get("author", "")}
                best_path = None
                best_score = 0.0
                for p, title, author in metas:
                    sc = max(score_candidate(target, title, author), score_candidate(target, p.stem, author))
                    if sc > best_score:
                        best_score = sc
                        best_path = p
                if best_path and best_score >= 0.65:
                    v["status"] = "matched_inbox"
                    v["epub_path"] = str(best_path)
                    v["error"] = None
                    matched += 1
            if any(v.get("epub_path") for v in vols):
                subj["status"] = "matched_inbox"
            continue

        if subj.get("epub_path") and Path(subj["epub_path"]).is_file():
            continue
        if subj.get("is_series"):
            # 系列条目无预设子卷时，将收件箱内所有匹配分卷收集进 volumes
            found = []
            for p, title, author in metas:
                sc = max(score_candidate(subj, title, author), score_candidate(subj, p.stem, author))
                if sc >= 0.68:
                    vp = parse_title_and_volume(title if title != p.stem else p.stem)
                    found.append({
                        "bangumi_id": None,
                        "url": subj.get("url"),
                        "name": title,
                        "name_cn": "",
                        "relation": "本地分卷",
                        "volume_key": vp["volume_key"],
                        "is_omnibus": vp["is_omnibus"],
                        "status": "matched_inbox",
                        "epub_path": str(p),
                        "zlib_book_id": None,
                        "zlib_hash": None,
                        "zlib_url": None,
                        "zlib_direct_url": None,
                        "zlib_search_url": subj.get("zlib_search_url"),
                        "zlib_title": None,
                        "zlib_filesize": None,
                        "error": None,
                    })
            if found:
                found.sort(key=lambda x: volume_sort_key(x.get("volume_key")))
                subj["volumes"] = found
                subj["status"] = "matched_inbox"
                subj["error"] = None
                matched += len(found)
                continue

        best_path = None
        best_score = 0.0
        for p, title, author in metas:
            sc = max(
                score_candidate(subj, title, author),
                score_candidate(subj, p.stem, author),
            )
            if sc > best_score:
                best_score = sc
                best_path = p
        if best_path and best_score >= 0.65:
            subj["status"] = "matched_inbox"
            subj["epub_path"] = str(best_path)
            subj["error"] = None
            matched += 1
    queue_path.write_text(json.dumps(queue, ensure_ascii=False, indent=2), encoding="utf-8")
    summary = {"inbox_epubs": len(epubs), "newly_matched": matched, "queue": str(queue_path)}
    print(json.dumps(summary, ensure_ascii=False), flush=True)
    return summary


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="cmd", required=True)

    p_rank = sub.add_parser("bangumi-rank", help="拉取 Bangumi 书籍榜单（支持按 tag 筛选）")
    p_rank.add_argument("--queue", type=Path, default=Path("data/corpus/bangumi_queue.json"))
    p_rank.add_argument("--category", choices=["novel", "lightnovel", "literature", "all"], default="novel")
    p_rank.add_argument("--tag", action="append", dest="tags", help="按 Tag 筛选，可多次传入（如 --tag 百合）")
    p_rank.add_argument("--sort", choices=["rank", "score", "heat"], default="rank")
    p_rank.add_argument("--top", type=int, default=60)
    p_rank.add_argument("--max-rank", type=int, default=None, help="最大排名上限；0 表示不限排名")
    p_rank.add_argument("--min-rating-count", type=int, default=None)
    p_rank.add_argument("--no-details", action="store_true")
    p_rank.add_argument("--no-expand-series", action="store_true", help="不拉取 Bangumi 系列子分卷")
    p_rank.add_argument("--include-non-japanese", action="store_true", help="包含非日文原著条目")
    p_rank.add_argument("--replace-queue", action="store_true", help="覆盖而非合并已有队列")
    p_rank.add_argument("--print-list", action="store_true", help="拉取完成后同时输出书目列表与链接")
    p_rank.add_argument("--format", choices=["markdown", "table", "json"], default="markdown")

    p_tags = sub.add_parser("tags", help="列举 Bangumi 日文书籍/轻小说常用 Tag 及示例作品")
    p_tags.add_argument("--queue", type=Path, default=Path("data/corpus/bangumi_queue.json"))
    p_tags.add_argument("--from-queue", action="store_true", help="仅从本地已有队列统计 Tag")
    p_tags.add_argument("--category", choices=["novel", "lightnovel", "literature", "all"], default="novel")
    p_tags.add_argument("--scan-top", type=int, default=120)
    p_tags.add_argument("--limit", type=int, default=40)
    p_tags.add_argument("--include-non-japanese", action="store_true")
    p_tags.add_argument("--format", choices=["markdown", "json"], default="markdown")

    p_list = sub.add_parser("list", help="输出当前 Bangumi 榜单队列及链接")
    p_list.add_argument("--queue", type=Path, default=Path("data/corpus/bangumi_queue.json"))
    p_list.add_argument("--limit", type=int, default=None)
    p_list.add_argument("--format", choices=["markdown", "table", "json"], default="markdown")

    p_login = sub.add_parser("zlib-login", help="登录 Z-Library 并保存本地会话（支持邮箱密码或 Cookie）")
    p_login.add_argument("--session", type=Path, default=DEFAULT_ZLIB_SESSION)
    p_login.add_argument("--domain", default=None)
    p_login.add_argument("--email", default=None)
    p_login.add_argument("--password", default=None)
    p_login.add_argument("--remix-userid", default=None)
    p_login.add_argument("--remix-userkey", default=None)

    p_zsearch = sub.add_parser("zlib-search", help="按 Bangumi 队列在 Z-Library 检索并预览匹配链接（不下载）")
    p_zsearch.add_argument("--queue", type=Path, default=Path("data/corpus/bangumi_queue.json"))
    p_zsearch.add_argument("--session", type=Path, default=DEFAULT_ZLIB_SESSION)
    p_zsearch.add_argument("--domain", default=None)
    p_zsearch.add_argument("--delay", type=float, default=2.0)
    p_zsearch.add_argument("--limit", type=int, default=20)
    p_zsearch.add_argument("--resolve-direct", action="store_true", help="同时请求 /eapi/book/{id}/{hash}/file 获取文件直链")
    p_zsearch.add_argument("--format", choices=["markdown", "table", "json"], default="markdown")

    p_zlib = sub.add_parser("zlib-fetch", help="按 Bangumi 榜单从 Z-Library 检索下载日文 EPUB")
    p_zlib.add_argument("--queue", type=Path, default=Path("data/corpus/bangumi_queue.json"))
    p_zlib.add_argument("--epub-dir", type=Path, default=Path("data/corpus/epubs"))
    p_zlib.add_argument("--session", type=Path, default=DEFAULT_ZLIB_SESSION)
    p_zlib.add_argument("--domain", default=None)
    p_zlib.add_argument("--delay", type=float, default=3.0)
    p_zlib.add_argument("--max-downloads", type=int, default=10)

    p_inbox = sub.add_parser("match-inbox", help="将本地目录中的 EPUB 匹配到 Bangumi 队列")
    p_inbox.add_argument("--queue", type=Path, default=Path("data/corpus/bangumi_queue.json"))
    p_inbox.add_argument("--inbox", type=Path, required=True)

    p_scan = sub.add_parser("scan-epubs", help="反向工作流：扫描本地 EPUB 目录并批量匹配 Bangumi 评分与 Tag")
    p_scan.add_argument("--inbox", type=Path, required=True)
    p_scan.add_argument("--output", type=Path, default=Path("data/corpus/epub_bangumi_catalog.json"))
    p_scan.add_argument("--tag", action="append", dest="tags")
    p_scan.add_argument("--min-score", type=float, default=0.0)
    p_scan.add_argument("--include-non-japanese", action="store_true", help="包含非日文 EPUB")
    p_scan.add_argument("--keep-duplicates", action="store_true", help="保留相同 Bangumi 条目的重复 EPUB 副本")
    p_scan.add_argument("--refresh", action="store_true", help="强制重跑全部 EPUB 的 Bangumi 匹配")
    p_scan.add_argument("--format", choices=["markdown", "json"], default="markdown")

    p_disc = sub.add_parser("zlib-discover", help="单次 Z-Lib 搜索获取候选并批量匹配 Bangumi 评分与 Tag")
    p_disc.add_argument("--query", required=True)
    p_disc.add_argument("--output", type=Path, default=Path("data/corpus/zlib_discover_queue.json"))
    p_disc.add_argument("--session", type=Path, default=DEFAULT_ZLIB_SESSION)
    p_disc.add_argument("--domain", default=None)
    p_disc.add_argument("--limit", type=int, default=30)
    p_disc.add_argument("--tag", action="append", dest="tags")
    p_disc.add_argument("--min-score", type=float, default=0.0)
    p_disc.add_argument("--resolve-direct", action="store_true")
    p_disc.add_argument("--format", choices=["markdown", "table", "json"], default="markdown")

    args = parser.parse_args()
    if args.cmd == "bangumi-rank":
        max_rank = args.max_rank if args.max_rank is not None else (0 if args.tags else 1000)
        min_rc = args.min_rating_count if args.min_rating_count is not None else (5 if args.tags else 20)
        sort_mode = args.sort if args.sort != "rank" or not args.tags else "heat"
        res = fetch_bangumi_rankings(
            args.queue,
            category=args.category,
            tags=args.tags,
            sort=sort_mode,
            top=args.top,
            max_rank=max_rank,
            min_rating_count=min_rc,
            japanese_only=not args.include_non_japanese,
            fetch_details=not args.no_details,
            expand_series=not args.no_expand_series,
            replace_queue=args.replace_queue,
            token=os.environ.get("BANGUMI_TOKEN"),
        )
        if args.print_list:
            print(format_bangumi_queue(res["subjects"], fmt=args.format), flush=True)
    elif args.cmd == "tags":
        list_bangumi_tags(
            queue_path=args.queue,
            from_queue=args.from_queue,
            category=args.category,
            scan_top=args.scan_top,
            limit=args.limit,
            japanese_only=not args.include_non_japanese,
            token=os.environ.get("BANGUMI_TOKEN"),
            fmt=args.format,
        )
    elif args.cmd == "list":
        data = json.loads(args.queue.read_text(encoding="utf-8"))
        print(format_bangumi_queue(data["subjects"], fmt=args.format, limit=args.limit), flush=True)
    elif args.cmd == "zlib-login":
        zlib_login_cmd(
            args.session,
            domain=args.domain,
            email=args.email,
            password=args.password,
            userid=args.remix_userid,
            userkey=args.remix_userkey,
        )
    elif args.cmd == "zlib-search":
        search_zlib_queue(
            args.queue,
            domain=args.domain,
            session_path=args.session,
            delay=args.delay,
            limit=args.limit,
            resolve_direct=args.resolve_direct,
            fmt=args.format,
        )
    elif args.cmd == "zlib-fetch":
        fetch_from_zlib(
            args.queue,
            args.epub_dir,
            domain=args.domain,
            session_path=args.session,
            delay=args.delay,
            max_downloads=args.max_downloads,
        )
    elif args.cmd == "match-inbox":
        match_inbox_epubs(args.queue, args.inbox)
    elif args.cmd == "scan-epubs":
        scan_epubs_to_bangumi(
            args.inbox,
            args.output,
            tags_filter=args.tags,
            min_score=args.min_score,
            japanese_only=not args.include_non_japanese,
            dedup_bangumi=not args.keep_duplicates,
            refresh=args.refresh,
            fmt=args.format,
            token=os.environ.get("BANGUMI_TOKEN"),
        )
    elif args.cmd == "zlib-discover":
        discover_zlib_to_bangumi(
            args.query,
            args.output,
            domain=args.domain,
            session_path=args.session,
            limit=args.limit,
            tags_filter=args.tags,
            min_score=args.min_score,
            resolve_direct=args.resolve_direct,
            fmt=args.format,
            token=os.environ.get("BANGUMI_TOKEN"),
        )


if __name__ == "__main__":
    main()
