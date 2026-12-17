"""用量化后的桌面模型校准温度并计算独立盲测指标。"""
import argparse
import json
from pathlib import Path
from time import perf_counter

import numpy as np
import onnxruntime as ort
from scipy.optimize import minimize_scalar
from scipy.special import logsumexp, softmax
from sklearn.metrics import f1_score
import torch
from tokenizers import Tokenizer

from dataset import rows
from export import export
from infer_teacher_soft import prepare
from model import Student
from train_teacher import index_slots, option, write


def predict(stream, tokenizer, slots, encoder, sense):
    for row in stream:
        start_time = perf_counter()
        items = prepare([row], tokenizer)
        if not items:
            yield row, None, None
            continue
        _, tokens, spans = items[0]
        hidden = encoder.run(None, {"input": tokens[None].numpy()})[0][0]
        words = np.stack([hidden[a:b].mean(0) for a, b in spans])
        start = row.sentence["morpheme_start"]

        def pool(span):
            return words[span[0] - start:span[1] - start].mean(0) if span else hidden[0]

        d = pool(row.point["dep_morpheme_range"])
        h = pool(row.point["head_morpheme_range"])
        features = np.concatenate((d, h, d * h, hidden[0]))[None]
        scores = sense.run(None, {"input": features})[0][0]
        legal = [slots[row.category][o["global_slot_key"]] for o in row.point["options"]]
        yield row, scores[legal].astype(float), (perf_counter() - start_time) * 1000


def fit(cal):
    valid = [(s, row.label) for row, s, _ in cal if s is not None]
    if not valid:
        raise ValueError("缺少有效校准数据")
    logits = np.full((len(valid), max(len(s) for s, _ in valid)), -np.inf)
    for i, (s, _) in enumerate(valid):
        logits[i, :len(s)] = s
    selected = np.array([s[y] for s, y in valid])
    def nll(t):
        return (logsumexp(logits / t, axis=1) - selected / t).mean()
    return float(minimize_scalar(nll, bounds=(.05, 20), method="bounded").x)


def baseline(data):
    pairs = [(option(r, r.label), option(r, r.fallback)) for r, _, _ in data if r.fallback is not None]
    if not pairs:
        return {"n": 0}
    gold, pred = zip(*pairs)
    return dict(n=len(pairs), accuracy=sum(a == b for a, b in pairs) / len(pairs),
                macro_f1=float(f1_score(gold, pred, average="macro")))


def metrics(data, temperature):
    gold, pred, times = [], [], []
    covered = correct = fixes = errors = comparable = paired_correct = 0
    bins = np.zeros(10)
    for r, scores, ms in data:
        if scores is None:
            continue
        prob = softmax(scores / temperature)
        idx = int(prob.argmax())
        confidence = float(prob[idx])
        hit = idx == r.label
        gold.append(option(r, r.label))
        pred.append(option(r, idx))
        times.append(ms)
        bins[min(9, int(confidence * 10))] += confidence - hit
        if confidence >= .85:
            covered += 1
            correct += hit
        if r.fallback is not None:
            comparable += 1
            paired_correct += hit
            if confidence >= .85:
                fixes += hit and r.fallback != r.label
                errors += not hit and r.fallback == r.label
    n = len(gold)
    base = baseline([x for x in data if x[1] is not None])
    return dict(total=len(data), evaluated=n, rule=base, accuracy=sum(a == b for a, b in zip(gold, pred)) / n if n else None,
                accuracy_gain=paired_correct / comparable - base["accuracy"] if comparable else None,
                macro_f1=float(f1_score(gold, pred, average="macro")) if n else None,
                ece=float(abs(bins).sum() / n) if n else None,
                mean_ms=float(np.mean(times)) if n else None, covered=covered,
                coverage=covered / len(data) if data else None, precision=correct / covered if covered else None,
                fixes=fixes, errors=errors, net=fixes - errors if comparable else None)


def report(data, temperature, slots):
    scores = {"all": metrics(data, temperature)}
    for scope in ("cross_author", "same_author", "in_book"):
        scores[scope] = metrics([x for x in data if x[0].eval_scope == scope], temperature)
    entries = {k: metrics([x for x in data if x[0].category == k], temperature) for k in slots}
    scores["entries"] = entries
    scores["deep_reasoning"] = [k for k, v in entries.items()
                                if (v["net"] is not None and v["net"] <= 0)
                                or (v["precision"] is not None and v["precision"] < .85)]
    scores["insufficient"] = [k for k, v in entries.items() if not v["covered"]]
    return scores


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("data", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("--resolver", required=True)
    parser.add_argument("--validation", action="store_true", help="仅报告首轮验证结果")
    args = parser.parse_args()
    state = torch.load(args.out / "student_best.pt", map_location="cpu", weights_only=True)
    student = Student()
    state["student"] = {k: v for k, v in state["student"].items() if not k.startswith("projection.")}
    student.load_state_dict(state["student"])
    tokenizer = Tokenizer.from_str(state["tokenizer"])
    slots = index_slots(state["slots"])
    package = args.out / "system1_v1"
    resolver = "sys1:" + args.resolver
    export(student, tokenizer, state["slots"], (1., 1.), resolver, package)
    options = ort.SessionOptions()
    options.intra_op_num_threads = 1
    def session(name):
        return ort.InferenceSession(str(package / (name + ".onnx")), options, providers=["CPUExecutionProvider"])
    encoder, sense = session("encoder"), session("sense")
    def infer(split):
        return list(predict(rows(args.data, split, slots), tokenizer, slots, encoder, sense))
    cal = infer("validation" if args.validation else "calibration")
    temperature = fit(cal)
    manifest = package / "manifest.json"
    meta = json.loads(manifest.read_text(encoding="utf-8"))
    meta["sense_temperature"] = temperature
    write(manifest, meta)
    state.update(temperatures=(temperature, 1.), resolver_id=resolver)
    torch.save(state, args.out / "calibrated.pt")
    if args.validation:
        result = report(cal, temperature, {r.category for r, _, _ in cal})
        result["sense_temperature"] = temperature
        write(args.out / "validation_report.json", result)
        print(result["all"])
        return
    blind = infer("blind_test")
    if not blind:
        raise ValueError("盲测集为空")
    write(args.out / "baseline_metrics.json", dict(calibration=baseline(cal), blind_test=baseline(blind)))
    result = report(blind, temperature, slots)
    result["calibration"] = metrics(cal, temperature)
    result["core_particles"] = metrics([x for x in blind if x[0].category.startswith("relation.case.")], temperature)
    result["sense_temperature"] = temperature
    result["package_bytes"] = sum(f.stat().st_size for f in package.iterdir())
    write(args.out / "blind_eval_report.json", result)
    print(result["all"], result["deep_reasoning"])


if __name__ == "__main__":
    main()
