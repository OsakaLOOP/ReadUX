"""用量化后的桌面模型校准温度并计算独立盲测或无泄漏 OOF 验证指标，附带 FP32 vs INT8 量化差分审计。"""
import argparse
from collections import Counter, defaultdict
import json
from pathlib import Path
import random
import subprocess
from tempfile import TemporaryDirectory
from time import perf_counter

import numpy as np
import onnxruntime as ort
from scipy.optimize import minimize, minimize_scalar
from scipy.special import logsumexp, softmax
from sklearn.metrics import f1_score
import torch
from tokenizers import Tokenizer

from dataset import groups, index_slots, option, write
from export import export, encode, needs_bidirectional_context
from model import Student
from audit_errors import audit


def current_git_commit():
    try:
        out = subprocess.check_output(
            ["git", "rev-parse", "--short", "HEAD"],
            stderr=subprocess.DEVNULL,
            text=True,
        ).strip()
        return out or None
    except Exception:
        return None


def predict(stream, tokenizer, slots, encoder, sense, cls_id, sep_id=None, max_seq_len=128):
    data = []
    enc = scoring = sentences = points = 0
    enc_times_ms = []
    for group in stream:
        sent = group[0].sentence
        start = sent["morpheme_start"]
        begin = perf_counter()
        want_bidir = sep_id is not None and any(needs_bidirectional_context(r.category) for r in group)
        tokens, spans = encode(
            tokenizer,
            sent,
            cls_id=cls_id,
            sep_id=sep_id,
            max_seq_len=max_seq_len,
            bidirectional=want_bidir,
        )
        hidden = encoder.run(None, {"input": tokens.numpy()})[0][0]
        words = np.array([hidden[a:b].mean(0) for a, b in spans])
        mid = perf_counter()
        dt = mid - begin
        enc += dt
        enc_times_ms.append(dt * 1000.0)
        sentences += 1
        features, valid = [], []
        for r in group:
            dep, head = r.point["dep_morpheme_range"], r.point["head_morpheme_range"]
            if any(x and not start <= x[0] < x[1] <= start + len(words) for x in (dep, head)):
                data.append((r, None, None))
                continue
            def pool(x):
                return words[x[0] - start:x[1] - start].mean(0) if x else hidden[0]
            d, h = pool(dep), pool(head)
            features.append(np.concatenate((d, h, d * h, hidden[0])))
            valid.append(r)
        if valid:
            logits = sense.run(None, {"input": np.stack(features)})[0]
            for r, row in zip(valid, logits):
                legal = [slots[r.category][o["global_slot_key"]] for o in r.point["options"]]
                data.append((r, row[legal].astype(float), legal))
            points += len(valid)
        scoring += perf_counter() - mid
    p50 = float(np.percentile(enc_times_ms, 50)) if enc_times_ms else 0.0
    p95 = float(np.percentile(enc_times_ms, 95)) if enc_times_ms else 0.0
    return data, dict(
        encode_ms_per_sentence=1000 * enc / max(1, sentences),
        encode_ms_p50=p50,
        encode_ms_p95=p95,
        score_ms_per_point=1000 * scoring / max(1, points),
        amortized_ms_per_point=1000 * (enc + scoring) / max(1, points),
        sentences=sentences,
    )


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
    return float(minimize_scalar(nll, bounds=(0.05, 20), method="bounded").x)


def baseline(data):
    pairs = [(option(r, r.label), option(r, r.fallback)) for r, _, _ in data if r.fallback is not None]
    if not pairs:
        return {"n": 0}
    gold, pred = zip(*pairs)
    return dict(
        n=len(pairs),
        accuracy=sum(a == b for a, b in pairs) / len(pairs),
        macro_f1=float(f1_score(gold, pred, average="macro")),
    )


def load_train_priors(out):
    train, natural = Counter(), Counter()
    w_info = json.loads((out / "weights.json").read_text("utf8"))
    weights = w_info["classes"]
    source_w = w_info.get("source") or {}
    q_llm = float(source_w.get("llm_synth", 1.0))
    q_syn = float(source_w.get("synthetic", 1.0))
    q_book = float(source_w.get("reviewed_book", 1.0))
    n_train = json.loads((out / "corpus.json").read_text("utf8"))["stats"]["train"]["points"]
    for row in json.loads((out / "audit_rows.json").read_text("utf8"))[:n_train]:
        key = row["gold"]
        q = q_llm if row.get("provenance") == "llm_synth" else (q_syn if row.get("text_source") == "synthetic" else q_book)
        train[key] += weights.get(key, 1.0) * q
        if row.get("origin") == "random" and row.get("text_source") != "synthetic":
            natural[key] += 1
    return train, natural


def calibrate(cal, out, slots, train_priors=None, use_prior_bias=True):
    temp = fit(cal)
    if train_priors is None:
        train, base_natural = load_train_priors(out)
    else:
        train, base_natural = train_priors
    natural = Counter(base_natural)
    for r, _, _ in cal:
        if r.origin == "random" and r.text_source != "synthetic":
            natural[option(r, r.label)] += 1
    temps, bias = {}, np.zeros(sum(map(len, slots.values())))
    for cat, keys in slots.items():
        rows = [(r, s, ids) for r, s, ids in cal if r.category == cat and s is not None]
        if not rows:
            continue
        def prior(counts):
            a = np.array([counts[k] + 1.0 for k in keys])
            return a / a.sum()
        delta = np.zeros_like(bias)
        if use_prior_bias and sum(natural[k] for k in keys):
            delta[list(keys.values())] = np.log(prior(natural) / prior(train))
        z = np.full((len(rows), len(keys)), -np.inf)
        adj = np.zeros_like(z)
        for i, (r, s, ids) in enumerate(rows):
            z[i, :len(s)] = s
            adj[i, :len(s)] = delta[ids]
        labels = [r.label for r, _, _ in rows]
        def objective(x):
            logits = (z + x[1] * adj) / (temp * np.exp(x[0]))
            return (logsumexp(logits, axis=1) - logits[np.arange(len(rows)), labels]).sum() + 5 * x[0] ** 2 + 3 * x[1] ** 2
        scale, tau = minimize(objective, [0.0, 0.0], bounds=[(-2, 2), (0, 1)]).x
        temps[cat] = float(temp * np.exp(scale))
        bias += tau * delta
    return dict(sense_temperature=temp, entry_temperatures=temps, slot_biases=bias.tolist())


def probabilities(data, meta):
    bias = np.array(meta["slot_biases"])
    for r, s, ids in data:
        t = meta["entry_temperatures"].get(r.category, meta["sense_temperature"])
        yield r, None if s is None else softmax((s + bias[ids]) / t), ids


def oof_probabilities(cal, out, slots, n_folds=5, use_prior_bias=True):
    """优先按 book_id（>=5 本书）否则按句分组做 K 折交叉校准，避免同书/同句泄漏。"""
    distinct_books = {
        (item[0].book_id or "").strip()
        for item in cal
        if (item[0].book_id or "").strip() and item[0].book_id != "synthetic"
    }
    use_book_group = len(distinct_books) >= n_folds
    grouped = defaultdict(list)
    for idx, item in enumerate(cal):
        r = item[0]
        if use_book_group and (r.book_id or "").strip():
            gkey = ("book", (r.book_id or "").strip())
        else:
            gkey = ("sent", r.sentence["sentence_text"], r.sentence["morpheme_start"])
        grouped[gkey].append(idx)
    keys = list(grouped.keys())
    grouping_name = "book" if use_book_group else "sentence"
    if len(keys) < 2:
        meta = calibrate(cal, out, slots, use_prior_bias=use_prior_bias)
        return list(probabilities(cal, meta)), grouping_name
    rng = random.Random(42)
    rng.shuffle(keys)
    # 按组大小降序贪心分配折，保证各折样本量均衡
    keys.sort(key=lambda g: len(grouped[g]), reverse=True)
    k = min(n_folds, len(keys))
    folds = [set() for _ in range(k)]
    for gkey in keys:
        smallest = min(range(k), key=lambda fi: len(folds[fi]))
        folds[smallest].update(grouped[gkey])
    priors = load_train_priors(out)
    oof = [None] * len(cal)
    for fold_idx in range(k):
        val_ids = folds[fold_idx]
        train_items = [item for idx, item in enumerate(cal) if idx not in val_ids]
        val_pairs = [(idx, cal[idx]) for idx in sorted(val_ids)]
        if not any(s is not None for _, s, _ in train_items):
            fold_meta = calibrate(cal, out, slots, train_priors=priors, use_prior_bias=use_prior_bias)
        else:
            fold_meta = calibrate(train_items, out, slots, train_priors=priors, use_prior_bias=use_prior_bias)
        for (idx, _), pred_item in zip(val_pairs, probabilities([x for _, x in val_pairs], fold_meta)):
            oof[idx] = pred_item
    return oof, grouping_name


def metrics(data, keys):
    gold, pred, curve = [], [], {str(t): [0, 0] for t in (0.8, 0.85, 0.9)}
    nll = brier = 0.0
    covered = correct = fixes = errors = comparable = paired_correct = 0
    bins = np.zeros(10)
    for r, scores, ms in data:
        if scores is None:
            continue
        prob = scores
        idx = int(prob.argmax())
        confidence = float(prob[idx])
        hit = idx == r.label
        gold.append(option(r, r.label))
        pred.append(option(r, idx))
        nll -= np.log(max(prob[r.label], 1e-30))
        brier += (prob ** 2).sum() - 2 * prob[r.label] + 1
        for t, v in curve.items():
            if confidence >= float(t):
                v[0] += 1
                v[1] += hit
        bins[min(9, int(confidence * 10))] += confidence - hit
        if confidence >= 0.85:
            covered += 1
            correct += hit
        if r.fallback is not None:
            comparable += 1
            paired_correct += hit
            if confidence >= 0.85:
                fixes += hit and r.fallback != r.label
                errors += not hit and r.fallback == r.label
    n = len(gold)
    base = baseline([x for x in data if x[1] is not None])
    gold_counts = Counter(gold)
    stable_labels = sorted(k for k, cnt in gold_counts.items() if cnt >= 5)
    f1_supported = float(f1_score(gold, pred, labels=sorted(set(gold)), average="macro")) if n else None
    f1_stable = (
        float(f1_score(gold, pred, labels=stable_labels, average="macro"))
        if stable_labels
        else f1_supported
    )
    return dict(
        total=len(data),
        evaluated=n,
        rule=base,
        accuracy=sum(a == b for a, b in zip(gold, pred)) / n if n else None,
        accuracy_gain=paired_correct / comparable - base["accuracy"] if comparable else None,
        macro_f1_all=float(f1_score(gold, pred, average="macro")) if n else None,
        ece=float(abs(bins).sum() / n) if n else None,
        macro_f1_supported=f1_supported,
        macro_f1_stable=f1_stable,
        stable_slots=len(stable_labels),
        supported_slots=len(set(gold)),
        total_slots=len(keys),
        zero_support_slots=sorted(set(keys) - set(gold)),
        brier=float(brier / n) if n else None,
        nll=float(nll / n) if n else None,
        thresholds={
            t: dict(covered=c, coverage=c / max(1, len(data)), precision=h / c if c else None)
            for t, (c, h) in curve.items()
        },
        covered=covered,
        coverage=covered / len(data) if data else None,
        precision=correct / covered if covered else None,
        fixes=fixes,
        errors=errors,
        net=fixes - errors if comparable else None,
    )


def report(data, slots):
    keys = [k for group in slots.values() for k in group]
    scores = dict(
        all=metrics(data, keys),
        entries={},
        insufficient=[],
        deep_reasoning=[],
        fast_local_watch=[],
        small_sample_warnings=[],
    )
    for scope in ("cross_author", "same_author", "in_book"):
        scores[scope] = metrics([x for x in data if x[0].eval_scope == scope], keys)
    for cat, options in slots.items():
        v = metrics([x for x in data if x[0].category == cat], options)
        scores["entries"][cat] = v
        if v["evaluated"] < 25 or v["covered"] < 8 or v["supported_slots"] < 2:
            scores["insufficient"].append(cat)
        elif (
            (v["net"] or 0) < 0
            or (v["errors"] >= 2 and v["errors"] / v["evaluated"] > 0.01)
            or v["precision"] < 0.85
            or (v["fixes"] == v["errors"] == 0 and v["accuracy_gain"] is not None and v["accuracy_gain"] <= 0)
        ):
            scores["deep_reasoning"].append(cat)
        else:
            if v["errors"] == 1 and v["errors"] / v["evaluated"] > 0.01:
                scores["small_sample_warnings"].append(dict(
                    category=cat,
                    evaluated=v["evaluated"],
                    errors=v["errors"],
                    precision=v["precision"],
                    net=v["net"],
                    note="单条误判触发 1% 比例阈值，样本量偏小建议继续补样观察",
                ))
            if v["errors"] == 0 and v["net"] == 0 and v["accuracy_gain"] > 0:
                scores["fast_local_watch"].append(cat)
    return scores


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("data", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("--resolver", required=True)
    parser.add_argument("--validation", action="store_true", help="仅报告先导验证结果（5 折 OOF 无泄漏校准）")
    parser.add_argument("--quantize-sense", action="store_true")
    parser.add_argument("--no-quantize-encoder", action="store_true")
    parser.add_argument("--no-prior-bias", action="store_true", help="仅做温度校准，不叠加自然分布先验偏置（便于低频槽位捞样轮）")
    args = parser.parse_args()
    state = torch.load(args.out / "student_best.pt", map_location="cpu", weights_only=True)
    sense_head = state.get("sense_head", "mlp")
    sep_id = state.get("sep_id")
    max_seq_len = int(state.get("max_seq_len", 128))
    student = Student(
        state["size"],
        state["modern"],
        eager=True,
        sense_head=sense_head,
        sep_id=sep_id,
        max_seq_len=max_seq_len,
    )
    state["student"] = {
        k: v for k, v in state["student"].items()
        if not k.startswith("projection.") and not k.startswith("projections.")
    }
    student.load_state_dict(state["student"])
    tokenizer = Tokenizer.from_str(state["tokenizer"])
    slots = index_slots(state["slots"])
    package = args.out / "system1_v1"
    resolver = "sys1:" + args.resolver

    with TemporaryDirectory() as fp32_tmp:
        fp32_dir = Path(fp32_tmp)
        export(
            student,
            tokenizer,
            state["slots"],
            (1.0, 1.0),
            resolver,
            package,
            quantize_sense=args.quantize_sense,
            quantize_encoder=not args.no_quantize_encoder,
            fp32_dir=fp32_dir,
            sep_id=sep_id,
            max_seq_len=max_seq_len,
        )
        options = ort.SessionOptions()
        options.intra_op_num_threads = 1

        def session(base_dir, name):
            return ort.InferenceSession(str(base_dir / (name + ".onnx")), options, providers=["CPUExecutionProvider"])

        encoder, sense = session(package, "encoder"), session(package, "sense")
        fp32_encoder, fp32_sense = session(fp32_dir, "encoder"), session(fp32_dir, "sense")

        def infer(split, enc_s=encoder, sen_s=sense):
            return predict(
                groups(args.data, split, slots),
                tokenizer,
                slots,
                enc_s,
                sen_s,
                state["cls_id"],
                sep_id=sep_id,
                max_seq_len=max_seq_len,
            )

        cal, timing = infer(state["validation"])
        use_prior_bias = not args.no_prior_bias
        meta = calibrate(cal, args.out, slots, use_prior_bias=use_prior_bias)
        if state["modern"]:
            meta.update(schema="readux.system1.modernbert.v2", cls_id=state["cls_id"])
        manifest = package / "manifest.json"
        write(manifest, dict(json.loads(manifest.read_text("utf8")), **meta))
        state.update(temperatures=(meta["sense_temperature"], 1.0), resolver_id=resolver, calibration=meta)
        torch.save(state, args.out / "calibrated.pt")
        args.validation = args.validation or state["validation"] == "validation"

        eval_target = "blind_test" if (state["validation"] == "calibration" and not args.validation) else state["validation"]
        if state["validation"] == "calibration" and not args.validation:
            raw, timing = infer("blind_test")
            if not raw:
                raise ValueError("盲测集为空")
            write(args.out / "baseline_metrics.json", dict(calibration=baseline(cal), blind_test=baseline(raw)))
            data = list(probabilities(raw, meta))
            eval_mode = "holdout_blind_test"
            oof_grouping = None
        else:
            data, oof_grouping = oof_probabilities(cal, args.out, slots, n_folds=5, use_prior_bias=use_prior_bias)
            eval_mode = "oof_5fold"

        # FP32 vs INT8 量化差分审计（与主评测同口径：blind_test 用 cal 拟合参数，pilot 用 5 折 OOF）
        fp32_raw, fp32_timing = infer(eval_target, fp32_encoder, fp32_sense)
        if eval_mode == "oof_5fold":
            fp32_eval_data, _ = oof_probabilities(fp32_raw, args.out, slots, n_folds=5, use_prior_bias=use_prior_bias)
        else:
            fp32_cal_raw, _ = infer(state["validation"], fp32_encoder, fp32_sense)
            fp32_meta = calibrate(fp32_cal_raw, args.out, slots, use_prior_bias=use_prior_bias)
            fp32_eval_data = list(probabilities(fp32_raw, fp32_meta))
        fp32_metrics = metrics(fp32_eval_data, state["slots"])

    result = report(data, slots)
    quant_audit = dict(
        fp32_accuracy=fp32_metrics["accuracy"],
        int8_accuracy=result["all"]["accuracy"],
        accuracy_drop=(
            (fp32_metrics["accuracy"] - result["all"]["accuracy"])
            if fp32_metrics["accuracy"] is not None and result["all"]["accuracy"] is not None
            else None
        ),
        fp32_macro_f1_stable=fp32_metrics["macro_f1_stable"],
        int8_macro_f1_stable=result["all"]["macro_f1_stable"],
        fp32_ece=fp32_metrics["ece"],
        int8_ece=result["all"]["ece"],
        fp32_encode_ms=fp32_timing["encode_ms_per_sentence"],
        int8_encode_ms=timing["encode_ms_per_sentence"],
        sense_quantized=bool(args.quantize_sense),
        encoder_quantized=not args.no_quantize_encoder,
    )
    result.update(
        timing,
        **meta,
        calibration_eval_mode=eval_mode,
        oof_grouping=oof_grouping,
        quantization_audit=quant_audit,
        sense_head=sense_head,
        git_commit=current_git_commit(),
        train_args=state.get("train_args"),
        route=state["route"],
        corpus=state["stats"],
        package_bytes=sum(f.stat().st_size for f in package.iterdir()),
    )
    result["calibration"] = metrics(list(probabilities(cal, meta)), state["slots"])
    result["core_particles"] = metrics(
        [x for x in data if x[0].category.startswith("relation.case.")],
        [k for k in state["slots"] if k.startswith("relation.case.")],
    )
    result["training"] = {
        p.stem: [json.loads(line) for line in p.read_text("utf8").splitlines()]
        for p in args.out.glob("*_trace.jsonl")
    }
    audit(args.out, data, result)
    write(args.out / ("validation_report.json" if args.validation else "blind_eval_report.json"), result)
    print(
        eval_mode,
        {k: result["all"][k] for k in ("accuracy", "macro_f1_stable", "macro_f1_supported", "coverage", "precision", "ece", "net")},
        "quant_drop=", quant_audit["accuracy_drop"],
        timing,
    )


if __name__ == "__main__":
    main()
