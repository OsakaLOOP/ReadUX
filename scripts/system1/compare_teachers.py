"""在同一份切分上横向对比多个 300M 教师并自动选用最优教师（支持多教师集成元数据输出）。"""
import argparse
import json
import math
from pathlib import Path
import re
import shutil
import subprocess
import sys

from dataset import write


def slug(name):
    return re.sub(r"[^a-zA-Z0-9._-]+", "_", name).strip("_")


def run_cmd(cmd):
    print("▶", *cmd, flush=True)
    with subprocess.Popen(cmd, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, bufsize=1) as proc:
        for line in proc.stdout:
            print(line, end="", flush=True)
        if proc.wait():
            raise subprocess.CalledProcessError(proc.returncode, cmd)


def compute_ensemble_weights(candidates):
    """按验证集负对数似然做 softmax 权重，优先强教师且避免弱教师被归零。"""
    if len(candidates) == 1:
        return [1.0]
    losses = [float(c["validation_loss"]) for c in candidates]
    min_l = min(losses)
    # 温度 0.15 控制权重区分度（0.036 NLL 差约对应 0.56 vs 0.44；0.08 差约对应 0.63 vs 0.37）
    raw = [math.exp(-(l - min_l) / 0.15) for l in losses]
    total = sum(raw)
    return [r / total for r in raw]


def main():
    p = argparse.ArgumentParser()
    p.add_argument("data", type=Path)
    p.add_argument("out", type=Path)
    p.add_argument("--backbones", nargs="+", required=True)
    p.add_argument("--matcher", type=Path)
    p.add_argument("--route", choices=["A", "B", "AB"], default="AB")
    p.add_argument("--vocab", type=int, default=32000)
    p.add_argument("--layers", type=int, default=None)
    p.add_argument("--layer-indices", type=str, default=None)
    p.add_argument("--katakana-aug", action="store_true", default=True)
    p.add_argument("--no-katakana-aug", dest="katakana_aug", action="store_false")
    p.add_argument("--epochs", type=int, default=12)
    p.add_argument("--batch", type=int, default=32)
    p.add_argument("--tokens", type=int, default=4096)
    p.add_argument("--patience", type=int, default=3)
    p.add_argument("--teacher-structure", action="store_true")
    p.add_argument("--select", choices=["val_loss", "composite", "macro_f1_supported"], default="composite")
    p.add_argument("--validation", action="store_true")
    p.add_argument("--finalize", action="store_true", help="选优后直接为胜出教师准备完整语料并复用其权重")
    args = p.parse_args()

    here = Path(__file__).parent
    mode = ["--validation"] if args.validation else []
    matcher = ["--matcher", str(args.matcher)] if args.matcher else []
    struct_flag = ["--teacher-structure"] if args.teacher_structure else []
    layer_flag = ["--layers", str(args.layers)] if args.layers else []
    idx_flag = ["--layer-indices", args.layer_indices] if args.layer_indices else []
    aug_flag = ["--katakana-aug"] if args.katakana_aug else ["--no-katakana-aug"]

    results = []
    for backbone in args.backbones:
        tag = slug(backbone)
        sub = args.out / "teachers" / tag
        sub.mkdir(parents=True, exist_ok=True)
        run_cmd([
            sys.executable, "-u", str(here / "prep_corpus.py"),
            str(args.data), str(sub),
            "--backbone", backbone, "--teacher-only", *matcher, *aug_flag, *mode,
        ])
        run_cmd([
            sys.executable, "-u", str(here / "train_teacher.py"),
            str(args.data), str(sub),
            "--epochs", str(args.epochs),
            "--batch", str(args.batch),
            "--tokens", str(args.tokens),
            "--patience", str(args.patience),
            "--select", args.select,
            *struct_flag,
        ])
        ev = json.loads((sub / "teacher_eval.json").read_text("utf8"))
        results.append(dict(
            backbone=backbone,
            tag=tag,
            dir=str(sub),
            select_score=ev.get("select_score", -ev["validation_loss"]),
            validation_loss=ev["validation_loss"],
            val_temperature=float(ev.get("val_temperature", 1.0)),
            accuracy=ev["accuracy"],
            macro_f1_stable=ev.get("macro_f1_stable"),
            macro_f1_supported=ev["macro_f1_supported"],
            cross_author_accuracy=ev.get("cross_author_accuracy"),
            cross_author_macro_f1_stable=ev.get("cross_author_macro_f1_stable"),
            epoch=ev.get("epoch"),
        ))

    results.sort(key=lambda r: r["select_score"], reverse=True)
    winner = results[0]
    ens_weights = compute_ensemble_weights(results)
    for r, w in zip(results, ens_weights):
        r["ensemble_weight"] = round(w, 4)

    summary = dict(
        select=args.select,
        teacher_structure=args.teacher_structure,
        winner=winner["backbone"],
        winner_tag=winner["tag"],
        candidates=results,
    )
    args.out.mkdir(parents=True, exist_ok=True)
    write(args.out / "teacher_comparison.json", summary)

    # 写出多教师集成配置供 extract_teacher_cache.py --ensemble 使用
    ensemble_cfg = dict(
        primary=winner["backbone"],
        teacher_structure=bool(args.teacher_structure),
        members=[
            dict(
                backbone=r["backbone"],
                tag=r["tag"],
                checkpoint=str(Path(r["dir"]) / "teacher_best.pt"),
                temperature=r["val_temperature"],
                weight=r["ensemble_weight"],
            )
            for r in results
        ],
    )
    write(args.out / "ensemble_teachers.json", ensemble_cfg)

    print("\n=== 教师横向对比汇总 ===", flush=True)
    for r in results:
        mark = "★" if r["backbone"] == winner["backbone"] else " "
        print(
            f"{mark} {r['backbone']}: val_loss={r['validation_loss']:.4f} "
            f"acc={r['accuracy']:.4f} f1_stable={r['macro_f1_stable']:.4f} "
            f"T={r['val_temperature']:.2f} w={r['ensemble_weight']:.2f} "
            f"cross_acc={r.get('cross_author_accuracy')}",
            flush=True,
        )

    if args.finalize:
        run_cmd([
            sys.executable, "-u", str(here / "prep_corpus.py"),
            str(args.data), str(args.out),
            "--backbone", winner["backbone"],
            "--route", args.route,
            "--vocab", str(args.vocab),
            *matcher, *layer_flag, *idx_flag, *aug_flag, *mode,
        ])
        win_dir = Path(winner["dir"])
        for fname in ("teacher_best.pt", "teacher_eval.json", "teacher_trace.jsonl", "weights.json"):
            src = win_dir / fname
            if src.exists():
                shutil.copy2(src, args.out / fname)
        corpus_path = args.out / "corpus.json"
        meta = json.loads(corpus_path.read_text("utf8"))
        meta["teacher_structure"] = bool(args.teacher_structure)
        write(corpus_path, meta)
        print(f"已选定最优教师 {winner['backbone']} 并完成语料与权重衔接", flush=True)


if __name__ == "__main__":
    main()
