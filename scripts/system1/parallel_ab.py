"""并行蒸馏，串行测量单线程推理延迟。"""
import json
import os
from pathlib import Path
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor
import torch
from dataset import write


def main():
    data,out,*mode = sys.argv[1:]
    out = Path(out)
    devices = torch.cuda.device_count()
    dirs = {"A":out/"A","B":out}
    for file in ("audit_rows.json","weights.json","teacher_trace.jsonl","teacher_eval.json"):
        link = dirs["A"]/file
        if not link.exists():
            link.hardlink_to(out/file)

    def run(route,script,*args):
        env = os.environ.copy()
        if devices:
            env["CUDA_VISIBLE_DEVICES"] = str(int(route=="B" and devices>1))
        cmd = [sys.executable,"-u",str(Path(__file__).with_name(script)),data,str(dirs[route]),*args]
        with subprocess.Popen(cmd,stdout=subprocess.PIPE,stderr=subprocess.STDOUT,text=True,env=env) as proc:
            for line in proc.stdout:
                print(f"[{route}] {line}",end="",flush=True)
            if proc.wait():
                raise subprocess.CalledProcessError(proc.returncode,cmd)

    def train(route):
        budget = ["--batch","96","--tokens","8192"] if devices<2 else ["--batch","192","--tokens","16384"]
        if route=="B":
            run(route,"pretrain_student.py",*budget)
        run(route,"train_student.py",*budget,*(["--compile"] if route=="B" else []))

    with ThreadPoolExecutor(2) as workers:
        list(workers.map(train,dirs))
    comparison = {}
    for route,folder in dirs.items():
        run(route,"calibrate_and_eval.py","--resolver","round1-"+route,*mode)
        name = "validation_report.json" if mode else "blind_eval_report.json"
        report = json.loads((folder/name).read_text("utf8"))
        comparison[route] = {k:report[k] for k in ("all","cross_author","package_bytes","encode_ms_per_sentence")}
    a,b = comparison.values()
    fa,fb = [r["cross_author"]["macro_f1_supported"] for r in (a,b)]
    if fa is not None and fb is not None:
        comparison["cross_author_delta"] = fa-fb
        if not mode:
            comparison["recommended"] = "A" if (fa-fb>=.015 and a["package_bytes"]<=25000000
                and a["encode_ms_per_sentence"]<=8 and a["all"]["ece"]<=.04) else "B"
    write(out/"comparison.json",comparison)
    print("A/B",[(k,comparison[k]["all"]["macro_f1_supported"]) for k in dirs],flush=True)


if __name__=="__main__":
    main()
