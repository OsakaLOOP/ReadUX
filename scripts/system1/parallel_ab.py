"""单卡串行满预算、多卡并行蒸馏，串行测量单线程推理延迟。"""
import argparse
from concurrent.futures import ThreadPoolExecutor
import json
import os
from pathlib import Path
import subprocess
import sys
import torch
from dataset import write


def main():
    p = argparse.ArgumentParser()
    p.add_argument("data", type=Path)
    p.add_argument("out", type=Path)
    p.add_argument("--routes", choices=["AB", "A", "B"], default="AB")
    p.add_argument("--epochs", type=int, default=22)
    p.add_argument("--batch", type=int, default=192)
    p.add_argument("--tokens", type=int, default=16384)
    p.add_argument("--a-lr", type=float, default=8e-5)
    p.add_argument("--a-llrd", type=float, default=0.92)
    p.add_argument("--a-warmup-epochs", type=int, default=2)
    p.add_argument("--polish-epochs", type=int, default=2)
    p.add_argument("--polish-lr", type=float, default=1.5e-5)
    p.add_argument("--ema-decay", type=float, default=0.996)
    p.add_argument("--sense-head", choices=["mlp", "swiglu"], default="swiglu")
    p.add_argument("--kd-mode", choices=["kl", "dkd"], default="dkd")
    p.add_argument("--dkd-alpha", type=float, default=1.0)
    p.add_argument("--dkd-beta", type=float, default=2.5)
    p.add_argument("--no-conf-weight", action="store_true")
    p.add_argument("--pool-balance", action="store_true")
    p.add_argument("--validation", action="store_true")
    p.add_argument("--no-prior-bias", action="store_true")
    args = p.parse_args()

    out = args.out
    mode = ["--validation"] if args.validation else []
    devices = torch.cuda.device_count()

    if args.routes == "AB":
        dirs = {"A": out / "A", "B": out}
    elif args.routes == "A":
        dirs = {"A": out / "A" if (out / "A" / "corpus.json").exists() else out}
    else:
        dirs = {"B": out}

    if "A" in dirs and dirs["A"] != out:
        for file in ("audit_rows.json", "weights.json", "teacher_trace.jsonl", "teacher_eval.json"):
            src = out / file
            link = dirs["A"] / file
            if src.exists() and not link.exists():
                link.hardlink_to(src)

    def run(route, script, *extra):
        env = os.environ.copy()
        if devices:
            env["CUDA_VISIBLE_DEVICES"] = str(int(route == "B" and devices > 1))
        cmd = [sys.executable, "-u", str(Path(__file__).with_name(script)), str(args.data), str(dirs[route]), *extra]
        with subprocess.Popen(cmd, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, env=env) as proc:
            for line in proc.stdout:
                print(f"[{route}] {line}", end="", flush=True)
            if proc.wait():
                raise subprocess.CalledProcessError(proc.returncode, cmd)

    common_student_flags = [
        "--epochs", str(args.epochs),
        "--polish-epochs", str(args.polish_epochs),
        "--polish-lr", str(args.polish_lr),
        "--ema-decay", str(args.ema_decay),
        "--sense-head", args.sense_head,
        "--kd-mode", args.kd_mode,
        "--dkd-alpha", str(args.dkd_alpha),
        "--dkd-beta", str(args.dkd_beta),
    ]
    if args.no_conf_weight:
        common_student_flags.append("--no-conf-weight")
    if args.pool_balance:
        common_student_flags.append("--pool-balance")

    def train(route):
        budget = ["--batch", str(args.batch), "--tokens", str(args.tokens)]
        if route == "B":
            run(route, "pretrain_student.py", *budget)
            run(route, "train_student.py", *budget, *common_student_flags, "--compile")
        else:
            run(
                route,
                "train_student.py",
                *budget,
                *common_student_flags,
                "--lr", str(args.a_lr),
                "--llrd", str(args.a_llrd),
                "--warmup-epochs", str(args.a_warmup_epochs),
            )

    if devices >= 2 and len(dirs) > 1:
        with ThreadPoolExecutor(len(dirs)) as workers:
            list(workers.map(train, dirs))
    else:
        for route in dirs:
            train(route)

    comparison = {}
    for route, folder in dirs.items():
        cal_extra = ["--no-prior-bias"] if args.no_prior_bias else []
        run(route, "calibrate_and_eval.py", "--resolver", "round1-" + route, *mode, *cal_extra)
        name = "validation_report.json" if mode else "blind_eval_report.json"
        report = json.loads((folder / name).read_text("utf8"))
        comparison[route] = {
            k: report.get(k)
            for k in (
                "all",
                "cross_author",
                "package_bytes",
                "encode_ms_per_sentence",
                "encode_ms_p50",
                "encode_ms_p95",
                "calibration_eval_mode",
                "quantization_audit",
            )
        }

    if "A" in comparison and "B" in comparison:
        a, b = comparison["A"], comparison["B"]
        fa, fb = [r["cross_author"]["macro_f1_supported"] for r in (a, b)]
        if fa is not None and fb is not None:
            comparison["cross_author_delta"] = fa - fb
            if not mode:
                comparison["recommended"] = (
                    "A"
                    if (
                        fa - fb >= 0.015
                        and a["package_bytes"] <= 25000000
                        and a["encode_ms_per_sentence"] <= 8
                        and a["all"]["ece"] <= 0.04
                    )
                    else "B"
                )
    write(out / "comparison.json", comparison)
    print("A/B", [(k, comparison[k]["all"]["macro_f1_supported"]) for k in dirs], flush=True)


if __name__ == "__main__":
    main()
