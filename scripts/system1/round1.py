"""从工作台正式导出目录或本地先导样本生成 Colab 训练包。"""
import argparse
from collections import Counter, defaultdict
import json
import os
from pathlib import Path
import random
import sqlite3
import zipfile

import msgpack

COMPILED = Path("configs/unidic-nlp/constructions/compiled")
OUTPUT = Path("target/system1-round1")
SQL = """SELECT s.id,s.category,s.selected,s.provenance,s.origin,c.payload,p.point,s.book,s.author
FROM pool s JOIN contexts c ON c.book=s.book AND c.version=coalesce(s.context_version,s.version)
 AND c.unit=s.unit AND c.sentence=s.sentence
JOIN sample_payloads p ON p.sample_id=s.id
WHERE s.split='train' AND s.status='confirmed' AND s.stale!=2 AND s.provenance!='llm_synth' AND s.layer!='attachment'
AND (s.sentence_hash=0 OR s.sentence_hash NOT IN
 (SELECT sentence_hash FROM pool WHERE split IN ('calibration','blind_test') AND sentence_hash!=0))
ORDER BY s.id"""



def key(text):
    return " ".join(text.split())


def split(db):
    groups = defaultdict(list)
    totals = Counter()
    for sid, category, label, source, origin, sentence, point, book, author in db.execute(SQL):
        row = dict(id=sid, provenance=source, origin=origin, book_id=book, author=author,
                   selected_option_id=label, sentence=msgpack.unpackb(sentence), point=msgpack.unpackb(point))
        slot = category, label
        groups[key(row["sentence"]["sentence_text"])].append((slot, row))
        totals[slot] += 1
    goals = {k: round(n * .18) for k, n in totals.items()}
    remaining = Counter(goals)
    rng = random.Random(42)
    order = list(groups)
    rng.shuffle(order)
    held = set()

    def take(ids):
        counts = Counter(k for i in ids for k, _ in groups[i])
        if all(n <= remaining[k] for k, n in counts.items()):
            held.update(ids)
            remaining.subtract(counts)

    for field in ("author", "book_id"):
        buckets = defaultdict(list)
        for i in order:
            values = {r[field] for _, r in groups[i]}
            if i not in held and len(values) == 1 and next(iter(values)):
                buckets[next(iter(values))].append(i)
        for ids in buckets.values():
            take(ids)
    for i in sorted(order, key=lambda i: min(totals[k] for k, _ in groups[i])):
        if i not in held:
            take([i])
    result = {"train": [], "validation": []}
    for i, group in groups.items():
        result["validation" if i in held else "train"].extend(r for _, r in group)
    books = {r["book_id"] for r in result["train"]}
    authors = {(r["author"] or "").strip().casefold() for r in result["train"]}
    for r in result["validation"]:
        r["eval_scope"] = ("in_book" if r["book_id"] in books else "same_author"
                           if (r["author"] or "").strip().casefold() in authors else "cross_author")
    return result, {f"{k}::{s}": dict(total=n, target=goals[k, s], validation=goals[k, s]-remaining[k, s])
                    for (k, s), n in totals.items()}


def distillation(db, archive, excluded, target):
    # 按书籍、单元、逻辑句顺序读取，同句多个裁决点共享一份上下文。
    from itertools import groupby
    genres = [("轻小说 网络小说", .38), ("现代小说 推理小说 历史小说", .25),
              ("百科 说明文 法律条文 行政说明 新闻 旅行指南 博客", .20), ("散文 随笔 传记", .17)]
    blocked = {h for h, in db.execute("SELECT DISTINCT sentence_hash FROM pool WHERE split!='train'")}
    query = """SELECT s.book,coalesce(s.context_version,s.version),s.unit,s.sentence,s.sentence_hash,s.id
               FROM pool s WHERE s.split='train' AND s.status='pending' AND s.layer!='attachment'
               AND s.genre IN ({}) AND s.book NOT IN (SELECT book FROM corpus WHERE split!='train')
               AND lower(trim(coalesce(s.author,''))) NOT IN
               (SELECT lower(trim(author)) FROM corpus WHERE split!='train' AND trim(author)!='')
               ORDER BY 1,2,3,4"""
    surfaces = bytearray()
    stats = {}
    count = 0
    with archive.open("data/unlabeled_distill.jsonl", "w") as stream:
        for names, share in genres:
            args = names.split()
            groups = [list(g) for _, g in groupby(db.execute(query.format(",".join("?"*len(args))), args),
                                                  lambda r: r[:4])]
            random.Random(42).shuffle(groups)
            n = sentences = 0
            for group in groups:
                if n >= round(target * share) and count >= 700000:
                    break
                book, version, unit, idx, h, _ = group[0]
                if h and h in blocked:
                    continue
                payload = db.execute("SELECT payload FROM contexts WHERE book=? AND version=? AND unit=? AND sentence=?",
                                     (book, version, unit, idx)).fetchone()
                if not payload:
                    continue
                sentence = msgpack.unpackb(payload[0])
                text = key(sentence["sentence_text"])
                if text in excluded:
                    continue
                if n >= round(target * share):
                    for token in sentence["tokens"]:
                        surfaces.extend((token["surface"]+"\n").encode())
                        count += 1
                    continue
                points = [msgpack.unpackb(p) for p, in db.execute(
                    "SELECT point FROM sample_payloads WHERE sample_id IN (" + ",".join("?"*len(group)) + ")",
                    [r[-1] for r in group])]
                points = [p for p in points if p["kind"] == "select_sense" and p["initial_tier"] == "fast_local"]
                if not points:
                    continue
                excluded.add(text)
                stream.write((json.dumps(dict(sentence=sentence, points=points), ensure_ascii=False,
                                         separators=(",", ":"))+"\n").encode())
                for token in sentence["tokens"]:
                    if count < 2000000:
                        surfaces.extend((token["surface"]+"\n").encode())
                        count += 1
                sentences += 1
                n += len(points)
            stats[names] = dict(sentences=sentences, points=n)
            print(names, stats[names], flush=True)
    archive.writestr("data/surfaces.txt", surfaces)
    return dict(genres=stats, surfaces=count)


def main():
    global OUTPUT
    parser = argparse.ArgumentParser()
    parser.add_argument("--db", type=Path)
    parser.add_argument("--out", type=Path, default=OUTPUT)
    parser.add_argument("--sets", type=Path, help="工作台正式导出目录")
    parser.add_argument("--points", type=int, default=200000)
    args = parser.parse_args()
    OUTPUT = args.out
    path = args.db or Path(os.environ["APPDATA"]) / "com.readux.app/annotations.sqlite"
    db = sqlite3.connect(path.as_uri() + "?mode=ro", uri=True)
    OUTPUT.mkdir(parents=True, exist_ok=True)
    excluded = set()
    summary = {}
    with zipfile.ZipFile(OUTPUT / "round1.zip", "w", zipfile.ZIP_DEFLATED, compresslevel=1) as z:
        if args.sets:
            for split_name in ("train", "calibration", "blind_test"):
                file = args.sets / (split_name + ".jsonl")
                with file.open("rb") as src, z.open("data/"+file.name, "w") as dest:
                    for line in src:
                        excluded.add(key(json.loads(line)["sentence"]["sentence_text"]))
                        dest.write(line)
        else:
            data, summary["slots"] = split(db)
            for name, samples in data.items():
                print(name, len(samples), flush=True)
                with z.open(f"data/{name}.jsonl", "w") as dest:
                    for r in samples:
                        excluded.add(key(r["sentence"]["sentence_text"]))
                        dest.write((json.dumps(r, ensure_ascii=False)+"\n").encode())
        if args.points:
            summary["pool"] = distillation(db, z, excluded, args.points)
        z.writestr("summary.json", json.dumps(summary, ensure_ascii=False, indent=2).encode())
        z.write(COMPILED / "construction_matcher.json", "construction_matcher.json")
        for file in Path(__file__).parent.glob("*.py"):
            if file.name != "round1.py":
                z.write(file, file.name)
    notebook(bool(args.sets))


def notebook(formal=False):
    cells = []
    def code(source):
        cells.append(dict(cell_type="code", metadata={}, execution_count=None, outputs=[],
                          source=source.splitlines(keepends=True)))

    code("""import zipfile, sys, subprocess, os, shutil, tempfile
from pathlib import Path
from google.colab import drive
drive.mount("/content/drive")
root = Path("/content/drive/MyDrive")
os.chdir(tempfile.mkdtemp(dir="/content"))
with zipfile.ZipFile(root / "round1.zip") as z:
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
run("-m","pip","install","transformers==4.57.6","onnx","onnxruntime","scikit-learn","scipy","orjson","sentencepiece")
""")
    code(f"""mode = {[] if formal else ["--validation"]}
route = "B"
run("prep_corpus.py","data","out","--matcher","construction_matcher.json","--route",route,*mode)
""")
    code('run("train_teacher.py","data","out")')
    code('run("extract_teacher_cache.py","data","out")')
    code('if route == "B": run("pretrain_student.py","data","out")')
    code('run("train_student.py","data","out","--compile")')
    code("""run("calibrate_and_eval.py","data","out","--resolver","round1-"+route,*mode)
with zipfile.ZipFile("round1-result.zip","w",zipfile.ZIP_DEFLATED) as z:
    for p in [*Path("out").glob("*.json*"), *Path("out/system1_v1").iterdir(), Path("summary.json"), Path("run.log")]:
        z.write(p)
shutil.copy2("round1-result.zip", root / ("round1-"+route+"-result.zip"))
from google.colab import files
files.download("round1-result.zip")""")
    doc = dict(nbformat=4, nbformat_minor=0, cells=cells,
               metadata=dict(accelerator="GPU", kernelspec=dict(name="python3", display_name="Python 3")))
    (OUTPUT / "round1.ipynb").write_text(json.dumps(doc, ensure_ascii=False), encoding="utf-8")


if __name__ == "__main__":
    main()
