"""从仓库根目录运行 python scripts/system1/round1.py，导出端依赖 msgpack。"""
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
SQL = """SELECT s.id,s.category,s.selected,s.provenance,s.origin,c.payload,p.point
FROM pool s JOIN contexts c ON c.book=s.book AND c.version=coalesce(s.context_version,s.version)
 AND c.unit=s.unit AND c.sentence=s.sentence
JOIN sample_payloads p ON p.sample_id=s.id
WHERE s.split='train' AND s.status='confirmed' AND s.stale=0 AND s.layer!='attachment'
AND (s.sentence_hash=0 OR s.sentence_hash NOT IN
 (SELECT sentence_hash FROM pool WHERE split IN ('calibration','blind_test') AND sentence_hash!=0))
ORDER BY s.id"""


def quotas():
    # 固定本轮工作台的顺序与权重，累计配额按四舍五入取整。
    groups = {
        "relation.case": ("ni de kara ha to mo ga yori", [1100, 800, 600, 800, 650, 550, 500, 250]),
        "relation.stack": ("de_mo ni_ha ni_mo to_ha toka", [350, 350, 350, 300, 250]),
        "relation.mod": ("no_attributive te_clause kedo_ga_clause to_tara_clause continuative_mod "
                         "adnominal_clause nagara_clause noni_clause shi_clause tte_quote",
                         [550, 550, 350, 350, 350, 250, 250, 250, 250, 250]),
        "mgroup": ("explanatory_nda te_ita te_shimatta copula_past", [450, 400, 300, 250]),
        "construction": ("tame toiu_adnominal you_to_suru tsumori_da", [350, 350, 250, 250]),
    }
    weights = {"passive_potential": 700}
    for prefix, (names, values) in groups.items():
        weights.update({f"{prefix}.{n}": v for n, v in zip(names.split(), values, strict=True)})
    entries = json.loads((COMPILED / "construction_entries.json").read_text("utf-8"))["entries"]
    total = sum(weights.values())
    prefix = before = 0
    for key, weight in weights.items():
        prefix += weight
        end = (prefix * 4000 + total // 2) // total
        senses = (["passive", "potential", "honorific", "spontaneous"] if key == "passive_potential"
                  else [s["id"] for s in entries[key]["senses"]])
        n, extra = divmod(end - before, len(senses))
        yield key, {s: n + (i < extra) for i, s in enumerate(senses)}
        before = end


def split(db):
    samples = defaultdict(list)
    for sid, key, label, source, origin, sentence, point in db.execute(SQL):
        samples[key, label].append(dict(id=sid, provenance=source, origin=origin,
                                        selected_option_id=label, sentence=msgpack.unpackb(sentence),
                                        point=msgpack.unpackb(point)))
    groups = defaultdict(list)
    remaining = {}
    report = {}
    for key, goals in quotas():
        gap = sum(max(0, n - len(samples[key, s])) for s, n in goals.items())
        if gap >= 60:
            continue
        print(key, gap)
        report[key] = dict(gap=gap, slots={})
        for sense, goal in goals.items():
            slot = key, sense
            rows = samples[slot]
            report[key]["slots"][sense] = dict(goal=goal, train=len(rows), validation=0)
            remaining[slot] = max(0, (len(rows) - goal + 2) // 5)
            for row in rows:
                groups[row["sentence"]["sentence_text"]].append((slot, row))

    # 指数分布的到达时间给出按长度加权的无放回抽样顺序。末尾留作验证。
    rng = random.Random(42)
    def priority(group):
        return rng.expovariate(len(group[0][1]["sentence"]["tokens"]))

    result = {"train": [], "validation": []}
    for group in sorted(groups.values(), key=priority, reverse=True):
        counts = Counter(slot for slot, row in group)
        hold = all(remaining[k] >= v for k, v in counts.items())
        for (key, sense), row in group:
            if hold:
                remaining[key, sense] -= 1
                stats = report[key]["slots"][sense]
                stats["train"] -= 1
                stats["validation"] += 1
            result["validation" if hold else "train"].append(row)
    return result, report


def main():
    db = Path(os.environ["APPDATA"]) / "com.readux.app/annotations.sqlite"
    data, report = split(sqlite3.connect(db.as_uri() + "?mode=ro", uri=True))
    OUTPUT.mkdir(parents=True, exist_ok=True)
    summary = OUTPUT / "summary.json"
    summary.write_text(json.dumps(report, ensure_ascii=False, indent=2), encoding="utf-8")
    archive = OUTPUT / "round1.zip"
    with zipfile.ZipFile(archive, "w", zipfile.ZIP_DEFLATED) as z:
        z.write(summary, summary.name)
        for name, rows in data.items():
            print(name, len(rows))
            z.writestr(f"data/{name}.jsonl", "".join(json.dumps(r, ensure_ascii=False) + "\n" for r in rows))
        z.write(COMPILED / "construction_matcher.json", "construction_matcher.json")
        for name in ("train_teacher", "train_student", "infer_teacher_soft", "dataset",
                     "model", "export", "calibrate_and_eval"):
            z.write(Path(__file__).with_name(name + ".py"), name + ".py")
    notebook()


def notebook():
    cells = []
    def code(source):
        cells.append(dict(cell_type="code", metadata={}, execution_count=None, outputs=[],
                          source=source.splitlines(keepends=True)))

    code("""import zipfile, sys, subprocess, os
from pathlib import Path
from google.colab import drive

drive.mount("/content/drive")
archive = Path("/content/drive/MyDrive/round1.zip")
if not archive.is_file():
    raise FileNotFoundError("请将 round1.zip 上传到 Google Drive 的「我的云端硬盘」根目录后重新运行。")
with zipfile.ZipFile(archive) as z:
    z.extractall("/content/readux")
os.chdir("/content/readux")
""")
    code("""
os.environ["USE_TF"] = "0"
def run(*args):
    subprocess.run([sys.executable, "-u", *args], check=True)
run("-m", "pip", "install", "-q", "transformers==4.57.6", "onnx", "onnxruntime", "scikit-learn", "scipy")
""")
    code('run("train_teacher.py", "data", "out", "--validation", "--matcher", "construction_matcher.json", "--batch", "16")')
    code('run("train_student.py", "data", "out", "--validation", "--batch", "16")')
    code("""run("calibrate_and_eval.py", "data", "out", "--validation", "--resolver", "round1-v1")
with zipfile.ZipFile("round1-result.zip", "w", zipfile.ZIP_DEFLATED) as z:
    for p in [*Path("out").glob("*.json"), *Path("out/system1_v1").iterdir(), Path("summary.json")]:
        z.write(p)
from google.colab import files
files.download("round1-result.zip")""")
    doc = dict(nbformat=4, nbformat_minor=0, cells=cells,
               metadata=dict(accelerator="GPU", kernelspec=dict(name="python3", display_name="Python 3")))
    (OUTPUT / "round1.ipynb").write_text(json.dumps(doc, ensure_ascii=False), encoding="utf-8")


if __name__ == "__main__":
    main()
