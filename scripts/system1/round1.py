"""从工作台正式导出目录或本地先导样本生成 Colab 训练包。"""
import argparse
from collections import Counter, defaultdict
import json
import math
import os
from pathlib import Path
import random
import sqlite3
import zipfile

COMPILED = Path("configs/unidic-nlp/constructions/compiled")
OUTPUT = Path("target/system1-round1")
FALLBACK_SQL = """SELECT s.id,s.category,s.selected,s.provenance,s.origin,c.payload,p.point,s.book,s.author,s.model
FROM pool s JOIN contexts c ON c.book=s.book AND c.version=coalesce(s.context_version,s.version)
 AND c.unit=s.unit AND c.sentence=s.sentence
JOIN sample_payloads p ON p.sample_id=s.id
WHERE s.split='train' AND s.status='confirmed' AND s.selected IS NOT NULL
  AND s.stale!=2 AND s.layer!='attachment'
  AND (s.origin IN ('random','synthesis') OR (?1 AND s.origin IN ('manual','legacy')))
  AND (s.provenance IN ('human','assisted','llm_verified','llm_corrected','llm_assist','legacy')
       OR (?2 AND s.origin='synthesis' AND s.provenance='llm_synth'))
  AND (s.sentence_hash=0 OR s.sentence_hash NOT IN
       (SELECT sentence_hash FROM pool WHERE split IN ('calibration','blind_test') AND sentence_hash!=0))
ORDER BY s.id"""


def key(text):
    return " ".join((text or "").split())


def is_train_only(r):
    return (
        r.get("book_id") == "synthetic"
        or r.get("text_source") == "synthetic"
        or r.get("provenance") == "llm_synth"
        or r.get("origin") == "manual"
    )


def source_bucket(r):
    if r.get("book_id") == "synthetic" or r.get("text_source") == "synthetic":
        return "synthetic"
    prov = r.get("provenance") or ""
    if prov == "llm_synth":
        return "unverified"
    if prov == "llm_verified":
        return "verified"
    if prov == "llm_corrected":
        return "corrected"
    return "human"


def sample_slot(r):
    cat = r.get("category")
    selected = r.get("selected_option_id")
    if not cat or not selected:
        point = r.get("point") or {}
        options = point.get("options") or []
        opt = next((o for o in options if o.get("option_id") == selected), None)
        if opt and opt.get("global_slot_key"):
            parts = opt["global_slot_key"].split("::", 1)
            if len(parts) == 2:
                return parts[0], parts[1]
    return cat or "", selected or ""


def load_pilot_pool_jsonl(path):
    rows = []
    with Path(path).open("r", encoding="utf-8") as f:
        for line in f:
            line = line.strip()
            if not line:
                continue
            r = json.loads(line)
            if "text_source" not in r:
                r["text_source"] = "synthetic" if r.get("book_id") == "synthetic" else "book"
            if not r.get("channel"):
                r["channel"] = "chat" if r.get("origin") == "chat_reserved" else "human"
            rows.append(r)
    return rows


def load_pilot_pool_sqlite(db, include_synth=False, include_manual=False):
    import msgpack
    print(
        "[WARN] 正在使用 Python SQLite 回退导出（未执行 Rust overlay_point_from_catalog）；"
        "推荐改用统一入口: cargo run -p readux-cli --bin system1-export -- --include-synth --include-manual",
        flush=True,
    )
    rows = []
    for sid, category, label, source, origin, sentence, point, book, author, model in db.execute(
        FALLBACK_SQL, (int(include_manual), int(include_synth))
    ):
        model_str = model or ""
        if model_str.startswith("chat:") or origin == "chat_reserved":
            channel = "chat"
        elif model_str.startswith("api:"):
            channel = "api"
        else:
            channel = "human"
        rows.append(dict(
            id=sid,
            category=category,
            provenance=source,
            origin=origin,
            book_id=book,
            author=author,
            text_source="synthetic" if book == "synthetic" else "book",
            channel=channel,
            selected_option_id=label,
            sentence=msgpack.unpackb(sentence),
            point=msgpack.unpackb(point),
        ))
    return rows


def summarize_slots(split_map):
    stats = {}
    for split_name, rows in split_map.items():
        for r in rows:
            cat, sid = sample_slot(r)
            slot_key = f"{cat}::{sid}"
            entry = stats.setdefault(
                slot_key,
                dict(
                    total=0,
                    splits={},
                    sources=dict(human=0, verified=0, corrected=0, unverified=0, synthetic=0),
                ),
            )
            entry["total"] += 1
            entry["splits"][split_name] = entry["splits"].get(split_name, 0) + 1
            entry["sources"][source_bucket(r)] += 1
    return dict(sorted(stats.items()))


def split(records):
    groups = defaultdict(list)
    totals = Counter()
    eligible_totals = Counter()
    for row in records:
        slot = sample_slot(row)
        sent_key = key(row["sentence"]["sentence_text"])
        groups[sent_key].append((slot, row))
        totals[slot] += 1

    # 任何包含 synthetic / llm_synth / manual 的句子组强制锁定在 train，绝不进入 val/validation。
    pinned_sents = {
        sent_key for sent_key, items in groups.items() if any(is_train_only(r) for _, r in items)
    }
    for sent_key, items in groups.items():
        if sent_key not in pinned_sents:
            for slot, _ in items:
                eligible_totals[slot] += 1

    # 预留约 20% 样本用于先导切分（后续按句二分为 val ~10% 与 validation ~10%）。
    goals = {}
    max_holds = {}
    for slot, total_n in totals.items():
        elig_n = eligible_totals[slot]
        # 至少保留 1 条在 train（若所有样本均为自然句）
        max_hold = max(0, elig_n - 1) if total_n == elig_n else elig_n
        max_holds[slot] = max_hold
        goals[slot] = min(round(total_n * 0.20), max_hold)

    remaining = Counter(goals)
    held_counts = Counter()
    rng = random.Random(42)
    order = [s for s in groups if s not in pinned_sents]
    rng.shuffle(order)
    held = set()
    target_total_held = sum(goals.values())

    def can_take_soft(counts, relax=1.35):
        if not counts:
            return False
        for k, n in counts.items():
            # 绝不掏空任何槽位的训练集
            if held_counts[k] + n > max_holds[k]:
                return False
            cap = max(goals[k], min(max_holds[k], math.ceil(goals[k] * relax) + (1 if goals[k] > 0 else 0)))
            if held_counts[k] + n > cap:
                return False
        return True

    def commit(ids, counts):
        held.update(ids)
        held_counts.update(counts)
        for k, n in counts.items():
            remaining[k] = max(0, remaining[k] - n)

    # 第一阶段：软容忍优先整作者/整书留出，避免因单槽位多出 1 条导致 cross_author 归零。
    for field in ("author", "book_id"):
        buckets = defaultdict(list)
        for i in order:
            values = {(r.get(field) or "").strip() for _, r in groups[i]}
            val = next(iter(values)) if len(values) == 1 else ""
            if i not in held and val:
                buckets[val].append(i)
        # 按体量适中优先（优先选能构成有效跨作者集且不超过总目标 60% 的作者/书）
        scored_buckets = []
        for bval, ids in buckets.items():
            cnts = Counter(k for i in ids for k, _ in groups[i])
            b_pts = sum(cnts.values())
            if b_pts == 0:
                continue
            scored_buckets.append((b_pts, bval, ids, cnts))
        # 先小后大容易凑齐多本书，但过滤掉太小的噪声作者放到后面
        scored_buckets.sort(key=lambda x: (abs(x[0] - max(20, target_total_held * 0.28)), x[1]))
        for b_pts, _, ids, cnts in scored_buckets:
            if sum(held_counts.values()) >= target_total_held * 1.10:
                break
            if can_take_soft(cnts, relax=1.35):
                commit(ids, cnts)

    # 第二阶段：用剩余配额逐句补齐稀有槽位。
    for i in sorted(order, key=lambda i: min(totals[k] for k, _ in groups[i])):
        if i in held:
            continue
        cnts = Counter(k for k, _ in groups[i])
        if cnts and all(n <= remaining[k] and held_counts[k] + n <= max_holds[k] for k, n in cnts.items()):
            commit([i], cnts)

    # 将 held 句子组按槽位平衡二分为 val (~10%, 早停选优) 与 validation (~10%, OOF 校准评估)。
    held_list = sorted(held, key=lambda i: (min(totals[k] for k, _ in groups[i]), i))
    val_sents, validation_sents = set(), set()
    val_counts, validation_counts = Counter(), Counter()
    for sent_key in held_list:
        slots_in_sent = [k for k, _ in groups[sent_key]]
        val_score = sum(val_counts[k] for k in slots_in_sent)
        eval_score = sum(validation_counts[k] for k in slots_in_sent)
        if eval_score <= val_score:
            validation_sents.add(sent_key)
            validation_counts.update(slots_in_sent)
        else:
            val_sents.add(sent_key)
            val_counts.update(slots_in_sent)

    if not val_sents and len(validation_sents) >= 2:
        move_sent = next(iter(validation_sents))
        validation_sents.remove(move_sent)
        val_sents.add(move_sent)

    result = {"train": [], "val": [], "validation": []}
    for sent_key, group in groups.items():
        if sent_key in val_sents:
            target_split = "val"
        elif sent_key in validation_sents:
            target_split = "validation"
        else:
            target_split = "train"
        result[target_split].extend(r for _, r in group)

    books = {
        r["book_id"]
        for r in result["train"]
        if r.get("book_id") and r.get("book_id") != "synthetic"
    }
    authors = {
        (r.get("author") or "").strip().casefold()
        for r in result["train"]
        if (r.get("author") or "").strip()
    }
    scope_counts = {}
    for split_name in ("val", "validation"):
        sc = Counter()
        for r in result[split_name]:
            author_key = (r.get("author") or "").strip().casefold()
            scope = (
                "in_book"
                if r.get("book_id") in books
                else "same_author"
                if author_key and author_key in authors
                else "cross_author"
            )
            r["eval_scope"] = scope
            sc[scope] += 1
        scope_counts[split_name] = dict(
            cross_author=sc["cross_author"],
            same_author=sc["same_author"],
            in_book=sc["in_book"],
        )

    slot_summary = summarize_slots(result)
    for (k, s), n in totals.items():
        slot_key = f"{k}::{s}"
        if slot_key in slot_summary:
            slot_summary[slot_key]["target_held"] = goals[k, s]
            slot_summary[slot_key]["val"] = slot_summary[slot_key]["splits"].get("val", 0)
            slot_summary[slot_key]["validation"] = slot_summary[slot_key]["splits"].get("validation", 0)
    return result, slot_summary, scope_counts


def distillation(db, archive, excluded, target, excluded_books=(), excluded_authors=()):
    # 按书籍、单元、逻辑句顺序读取，同句多个裁决点共享一份上下文。
    from itertools import groupby
    import msgpack

    genres = [
        ("轻小说 网络小说", 0.36),
        ("现代小说 推理小说 历史小说", 0.24),
        ("百科 说明文 法律条文 行政说明 新闻 旅行指南 博客", 0.19),
        ("散文 随笔 传记", 0.16),
    ]
    known_genres = [g for names, _ in genres for g in names.split()]
    blocked = {h for h, in db.execute("SELECT DISTINCT sentence_hash FROM pool WHERE split!='train'")}
    excl_books_set = {b for b in excluded_books if b}
    excl_authors_set = {a.strip().casefold() for a in excluded_authors if (a or "").strip()}

    base_where = """FROM pool s WHERE s.split='train' AND s.status='pending'
               AND s.stale!=2 AND s.layer!='attachment' AND s.book!='synthetic'
               AND s.book NOT IN (SELECT book FROM corpus WHERE split!='train')
               AND lower(trim(coalesce(s.author,''))) NOT IN
               (SELECT lower(trim(author)) FROM corpus WHERE split!='train' AND trim(author)!='')"""
    query_in = (
        "SELECT s.book,coalesce(s.context_version,s.version),s.unit,s.sentence,s.sentence_hash,s.author,s.id "
        + base_where
        + " AND s.genre IN ({}) ORDER BY 1,2,3,4"
    )
    query_other = (
        "SELECT s.book,coalesce(s.context_version,s.version),s.unit,s.sentence,s.sentence_hash,s.author,s.id "
        + base_where
        + " AND (s.genre IS NULL OR s.genre NOT IN ({})) ORDER BY 1,2,3,4"
    )

    surfaces = bytearray()
    stats = {}
    by_category = Counter()
    count = 0
    total_points = 0
    skipped_eval_scope = 0

    buckets = [(names, round(target * share), query_in, names.split()) for names, share in genres]
    buckets.append(("其他体裁", None, query_other, known_genres))

    with archive.open("data/unlabeled_distill.jsonl", "w") as stream:
        for names, quota, sql_tpl, args in buckets:
            if quota is None:
                quota = max(round(target * 0.05), max(0, target - total_points))
            groups = [
                list(g)
                for _, g in groupby(
                    db.execute(sql_tpl.format(",".join("?" * len(args))), args),
                    lambda r: r[:4],
                )
            ]
            random.Random(42).shuffle(groups)
            n = sentences = 0
            for group in groups:
                if n >= quota and count >= 700000:
                    break
                book, version, unit, idx, h, author, _ = group[0]
                if h and h in blocked:
                    continue
                if book in excl_books_set or ((author or "").strip().casefold() in excl_authors_set):
                    skipped_eval_scope += 1
                    continue
                payload = db.execute(
                    "SELECT payload FROM contexts WHERE book=? AND version=? AND unit=? AND sentence=?",
                    (book, version, unit, idx),
                ).fetchone()
                if not payload:
                    continue
                sentence = msgpack.unpackb(payload[0])
                text = key(sentence["sentence_text"])
                if text in excluded:
                    continue
                if n >= quota:
                    for token in sentence["tokens"]:
                        surfaces.extend((token["surface"] + "\n").encode())
                        count += 1
                    continue
                points = [
                    msgpack.unpackb(p)
                    for p, in db.execute(
                        "SELECT point FROM sample_payloads WHERE sample_id IN (" + ",".join("?" * len(group)) + ")",
                        [r[-1] for r in group],
                    )
                ]
                points = [p for p in points if p["kind"] == "select_sense" and p["initial_tier"] == "fast_local"]
                if not points:
                    continue
                excluded.add(text)
                stream.write(
                    (json.dumps(dict(sentence=sentence, points=points), ensure_ascii=False, separators=(",", ":")) + "\n").encode()
                )
                for p in points:
                    opts = p.get("options") or []
                    if opts and opts[0].get("global_slot_key"):
                        by_category[opts[0]["global_slot_key"].split("::", 1)[0]] += 1
                for token in sentence["tokens"]:
                    if count < 2000000:
                        surfaces.extend((token["surface"] + "\n").encode())
                        count += 1
                sentences += 1
                n += len(points)
            total_points += n
            stats[names] = dict(sentences=sentences, points=n)
            print(names, stats[names], flush=True)
    archive.writestr("data/surfaces.txt", surfaces)
    return dict(
        genres=stats,
        by_category=dict(sorted(by_category.items())),
        total_points=total_points,
        surfaces=count,
        skipped_eval_scope_sentences=skipped_eval_scope,
    )


def main():
    global OUTPUT
    parser = argparse.ArgumentParser()
    parser.add_argument("--db", type=Path)
    parser.add_argument("--out", type=Path, default=OUTPUT)
    parser.add_argument("--sets", type=Path, help="工作台正式导出目录")
    parser.add_argument("--pilot-pool", type=Path, help="Rust 侧导出的先导候选池 JSONL")
    parser.add_argument("--include-synth", action="store_true", help="无 --pilot-pool 时的 SQLite 回退参数")
    parser.add_argument("--include-manual", action="store_true", help="无 --pilot-pool 时的 SQLite 回退参数")
    parser.add_argument("--points", type=int, default=200000)
    args = parser.parse_args()
    OUTPUT = args.out
    path = args.db or Path(os.environ["APPDATA"]) / "com.readux.app/annotations.sqlite"
    db = sqlite3.connect(path.as_uri() + "?mode=ro", uri=True) if path.exists() else None
    OUTPUT.mkdir(parents=True, exist_ok=True)
    excluded = set()
    excluded_books = set()
    excluded_authors = set()
    summary = {"mode": "formal" if args.sets else "pilot"}
    with zipfile.ZipFile(OUTPUT / "round1.zip", "w", zipfile.ZIP_DEFLATED, compresslevel=1) as z:
        if args.sets:
            formal_splits = {}
            for split_name in ("train", "calibration", "blind_test"):
                file = args.sets / (split_name + ".jsonl")
                rows = []
                with file.open("rb") as src, z.open("data/" + file.name, "w") as dest:
                    for line in src:
                        if not line.strip():
                            continue
                        obj = json.loads(line)
                        excluded.add(key(obj["sentence"]["sentence_text"]))
                        rows.append(obj)
                        dest.write(line)
                formal_splits[split_name] = rows
            summary["splits"] = {k: len(v) for k, v in formal_splits.items()}
            summary["slots"] = summarize_slots(formal_splits)
        else:
            if args.pilot_pool:
                records = load_pilot_pool_jsonl(args.pilot_pool)
            elif db is not None:
                records = load_pilot_pool_sqlite(db, args.include_synth, args.include_manual)
            else:
                raise FileNotFoundError("需要提供 --pilot-pool 或可访问的 --db")
            data, summary["slots"], scope_counts = split(records)
            summary["splits"] = {k: len(v) for k, v in data.items()}
            summary["eval_scopes"] = scope_counts
            for name, samples in data.items():
                print(name, len(samples), flush=True)
                with z.open(f"data/{name}.jsonl", "w") as dest:
                    for r in samples:
                        excluded.add(key(r["sentence"]["sentence_text"]))
                        dest.write((json.dumps(r, ensure_ascii=False) + "\n").encode())
            print("eval_scopes", scope_counts, flush=True)
            if scope_counts["validation"]["cross_author"] == 0:
                print(
                    "[WARN] validation 集中 cross_author=0，跨作者泛化将无法评估，建议在工作台增加整书留出或检查作者字段",
                    flush=True,
                )
            # 防止 pilot 留出的跨作者/跨书评估样本的同书其他句子泄漏进无标蒸馏池
            train_books = {r.get("book_id") for r in data["train"] if r.get("book_id")}
            train_authors = {(r.get("author") or "").strip().casefold() for r in data["train"] if (r.get("author") or "").strip()}
            for name in ("val", "validation"):
                for r in data[name]:
                    b = r.get("book_id")
                    a = (r.get("author") or "").strip().casefold()
                    if b and b != "synthetic" and b not in train_books:
                        excluded_books.add(b)
                    if a and a not in train_authors:
                        excluded_authors.add(a)
        if args.points and db is not None:
            summary["pool"] = distillation(
                db, z, excluded, args.points,
                excluded_books=excluded_books,
                excluded_authors=excluded_authors,
            )
        z.writestr("summary.json", json.dumps(summary, ensure_ascii=False, indent=2).encode())
        z.write(COMPILED / "construction_matcher.json", "construction_matcher.json")
        for file in Path(__file__).parent.glob("*.py"):
            if file.name != "round1.py":
                z.write(file, file.name)
    notebook(bool(args.sets))


def notebook(formal=False):
    cells = []

    def code(source):
        cells.append(dict(
            cell_type="code",
            metadata={},
            execution_count=None,
            outputs=[],
            source=source.splitlines(keepends=True),
        ))

    code(f"""# === 第四轮实验配置（可直接修改，无需重新打包上传 ZIP） ===
FORMAL_MODE = {formal}
TEACHER_BACKBONES = [
    "sbintuitions/modernbert-ja-310m",
    "tohoku-nlp/bert-large-japanese-v2",
]
TEACHER_ENSEMBLE = True        # 双教师校准概率集成 + 同家族 3-anchor 表征对齐
TEACHER_STRUCTURE = False      # 消融项：给教师注入 upos/deprel/quote_depth 残差
TEACHER_EPOCHS = 12
TEACHER_BATCH = 32
TEACHER_TOKENS = 4096
TEACHER_PATIENCE = 3
TEACHER_SELECT = "composite"   # "composite" / "val_loss" / "macro_f1_supported"

ROUTES = "A"                   # "A" / "AB" / "B"
VOCAB_SIZE = 32000             # 支持任意正整数，如 16000 / 24000 / 32000（ModernBERT 上限 32000）
KATAKANA_AUG = True            # 训练集普通名词片假名表记增强（缓解 ユカタ/ミイリ 等片假名回退场所）
STUDENT_A_LAYERS = None        # None=10层全量；7=[0,1,2,3,5,7,9]；8=[0,1,2,3,4,6,8,9]
STUDENT_A_LAYER_INDICES = None # 显式覆盖选层，如 "0,1,2,3,5,7,9"
STUDENT_A_LR = 8e-5
STUDENT_A_LLRD = 0.92
STUDENT_A_WARMUP_EPOCHS = 2
STUDENT_EPOCHS = 22
POLISH_EPOCHS = 2              # 阶段三低 LR 长尾校准精修轮数
POLISH_LR = 1.5e-5
EMA_DECAY = 0.996              # 0 关闭 EMA
SENSE_HEAD = "swiglu"          # "swiglu" / "mlp"
KD_MODE = "dkd"                # "dkd" / "kl"
DKD_ALPHA = 1.0
DKD_BETA = 2.5
CONF_WEIGHT = True             # 无标池教师熵置信度加权
POOL_BALANCE = True            # 无标池稀有活跃类别轻度过采样
NO_PRIOR_BIAS = False          # 捞低频真样本轮设为 True，仅温度校准不加自然先验偏置
""")

    code("""import zipfile, sys, subprocess, os, shutil, tempfile
from pathlib import Path
local_zip = Path("/content/round1.zip")
root = None
if local_zip.exists():
    zip_path = local_zip
    print("使用本地上传包（跳过 Drive 挂载）:", zip_path, flush=True)
else:
    from google.colab import drive
    drive.mount("/content/drive")
    root = Path("/content/drive/MyDrive")
    zip_path = root / "round1.zip"
os.chdir(tempfile.mkdtemp(dir="/content"))
with zipfile.ZipFile(zip_path) as z:
    z.extractall()
os.environ.update(USE_TF="0", PYTHONUNBUFFERED="1", TOKENIZERS_PARALLELISM="false")
def run(*args):
    print("▶", *args, flush=True)
    with subprocess.Popen([sys.executable, "-u", *args], stdout=subprocess.PIPE,
                          stderr=subprocess.STDOUT, text=True, bufsize=1) as proc, open("run.log","a",encoding="utf8") as log:
        for line in proc.stdout:
            print(line, end="", flush=True)
            log.write(line)
        if proc.wait():
            raise subprocess.CalledProcessError(proc.returncode, args)
run("-m","pip","install","transformers==4.57.6","sentencepiece","protobuf>=7.36.1","onnx","onnxruntime","scikit-learn","scipy","orjson")
""")

    code("""mode = [] if FORMAL_MODE else ["--validation"]
teacher_extra = ["--teacher-structure"] if TEACHER_STRUCTURE else []
aug_extra = ["--katakana-aug"] if KATAKANA_AUG else ["--no-katakana-aug"]
layer_extra = []
if STUDENT_A_LAYER_INDICES:
    layer_extra = ["--layer-indices", str(STUDENT_A_LAYER_INDICES)]
elif STUDENT_A_LAYERS:
    layer_extra = ["--layers", str(STUDENT_A_LAYERS)]

if len(TEACHER_BACKBONES) > 1:
    run("compare_teachers.py", "data", "out",
        "--matcher", "construction_matcher.json",
        "--route", ROUTES, "--vocab", str(VOCAB_SIZE),
        "--epochs", str(TEACHER_EPOCHS), "--batch", str(TEACHER_BATCH),
        "--tokens", str(TEACHER_TOKENS), "--patience", str(TEACHER_PATIENCE),
        "--select", TEACHER_SELECT,
        "--backbones", *TEACHER_BACKBONES,
        "--finalize", *teacher_extra, *layer_extra, *aug_extra, *mode)
else:
    run("prep_corpus.py", "data", "out",
        "--matcher", "construction_matcher.json",
        "--backbone", TEACHER_BACKBONES[0],
        "--route", ROUTES, "--vocab", str(VOCAB_SIZE),
        *layer_extra, *aug_extra, *mode)
    run("train_teacher.py", "data", "out",
        "--epochs", str(TEACHER_EPOCHS), "--batch", str(TEACHER_BATCH),
        "--tokens", str(TEACHER_TOKENS), "--patience", str(TEACHER_PATIENCE),
        "--select", TEACHER_SELECT,
        *teacher_extra)
""")

    code("""cache_extra = ["--ensemble"] if (TEACHER_ENSEMBLE and len(TEACHER_BACKBONES) > 1) else []
run("extract_teacher_cache.py", "data", "out", *cache_extra)
""")

    code("""ab_args = [
    "--routes", ROUTES,
    "--epochs", str(STUDENT_EPOCHS),
    "--a-lr", str(STUDENT_A_LR),
    "--a-llrd", str(STUDENT_A_LLRD),
    "--a-warmup-epochs", str(STUDENT_A_WARMUP_EPOCHS),
    "--polish-epochs", str(POLISH_EPOCHS),
    "--polish-lr", str(POLISH_LR),
    "--ema-decay", str(EMA_DECAY),
    "--sense-head", SENSE_HEAD,
    "--kd-mode", KD_MODE,
    "--dkd-alpha", str(DKD_ALPHA),
    "--dkd-beta", str(DKD_BETA),
]
if not CONF_WEIGHT:
    ab_args.append("--no-conf-weight")
if POOL_BALANCE:
    ab_args.append("--pool-balance")
if NO_PRIOR_BIAS:
    ab_args.append("--no-prior-bias")
run("parallel_ab.py", "data", "out", *ab_args, *mode)
""")

    code("""with zipfile.ZipFile("round1-result.zip","w",zipfile.ZIP_DEFLATED) as z:
    folders = [Path("out")]
    if (Path("out/A")).exists():
        folders.append(Path("out/A"))
    for folder in folders:
        for p in folder.glob("*.json*"):
            if p.name != "audit_rows.json":
                z.write(p)
        pkg = folder / "system1_v1"
        if pkg.exists():
            for p in pkg.iterdir():
                z.write(p)
    teachers_dir = Path("out/teachers")
    if teachers_dir.exists():
        for p in teachers_dir.glob("*/*.json*"):
            if p.name != "audit_rows.json":
                z.write(p)
    if Path("summary.json").exists():
        z.write("summary.json")
    if Path("run.log").exists():
        z.write("run.log")
shutil.copy2("round1-result.zip", Path("/content/round1-result.zip"))
if root is not None:
    shutil.copy2("round1-result.zip", root / "round1-AB-result.zip")
from google.colab import files
files.download("round1-result.zip")""")

    doc = dict(
        nbformat=4,
        nbformat_minor=0,
        cells=cells,
        metadata=dict(accelerator="GPU", kernelspec=dict(name="python3", display_name="Python 3")),
    )
    (OUTPUT / "round1.ipynb").write_text(json.dumps(doc, ensure_ascii=False), encoding="utf-8")


if __name__ == "__main__":
    main()
