"""从训练检查点导出桌面端 System 1 模型目录。"""
from functools import lru_cache
import argparse
import json
from pathlib import Path
from tempfile import TemporaryDirectory

import torch

from tokenizers import Tokenizer, models, trainers, decoders
from model import Student


def catalog_slots(previous=(), path=None):
    path = path or Path(__file__).resolve().parents[2] / "configs/unidic-nlp/constructions/compiled/construction_matcher.json"
    matcher = json.loads(path.read_text(encoding="utf-8"))
    keys = {"L4.passive_potential::" + v for v in ("passive", "potential", "honorific", "spontaneous")}
    for group in ("rules", "relation_rules", "morphology_group_rules"):
        for rule in matcher[group]:
            pool = rule.get("disambiguation_pool")
            if pool and pool["default_tier"] == "fast_local":
                keys.update(rule["entry_id"] + "::" + sid for sid in pool["sense_display_map"])
    slots = list(previous) + sorted(keys.difference(previous))
    if len(slots) > 256 or len(set(slots)) != len(slots):
        raise ValueError("槽位超过 256 或存在重复项")
    return slots


def train_tokenizer(surfaces):
    tokenizer = Tokenizer(models.Unigram())
    special = ["[UNK]", "[CLS]"] + [f"<0x{i:02X}>" for i in range(256)]
    trainer = trainers.UnigramTrainer(vocab_size=24000, special_tokens=special, unk_token="[UNK]",
                                      show_progress=False)
    from collections import Counter
    import math
    counts = Counter(surfaces)
    tokenizer.train_from_iterator((w for w, n in counts.items() for _ in range(n)), trainer)
    spec = json.loads(tokenizer.to_str())
    vocab = spec["model"]["vocab"]
    used = {w for w, _ in vocab}
    total = sum(counts.values())
    for word, n in counts.most_common():
        if len(vocab) >= 24000:
            break
        if word and word not in used:
            vocab.append([word, math.log(n / total)])
    spec["model"]["byte_fallback"] = True
    # 字节槽仅用于未登录字符。原文中的字面量应按普通文本切分。
    spec["added_tokens"] = []
    tokenizer = Tokenizer.from_str(json.dumps(spec))
    tokenizer.decoder = decoders.ByteFallback()
    return tokenizer


@lru_cache(maxsize=131072)
def tokenize(tokenizer, surface):
    return tokenizer.encode(surface, add_special_tokens=False).ids or [0]


def encode(tokenizer, sentence, *, with_context=False, cls_id=1):
    def pieces(t):
        return [[i, t["upos"], t["deprel"], t["quote_depth"]]
                for i in tokenize(tokenizer, t["surface"])]

    rows, spans = [], []
    for token in sentence["tokens"]:
        ids = pieces(token)
        if not ids or len(rows) + len(ids) > 127:
            break
        spans.append((len(rows), len(rows) + len(ids)))
        rows.extend(ids)
    previous = []
    context = []
    for token in reversed(sentence["previous_tokens"]):
        ids = pieces(token)
        if len(previous) + len(ids) > min(32, 127 - len(rows)):
            break
        previous = ids + previous
        context.append(token["surface"])
    offset = 1 + len(previous)
    result = torch.tensor([[[cls_id, 0, 0, 0]] + previous + rows]), [(a + offset, b + offset) for a, b in spans]
    return (*result, context[::-1]) if with_context else result


def export(student, tokenizer, slots, temperatures, resolver, directory, calibration=None):
    from onnxruntime.quantization import QuantType, quantize_dynamic
    import onnxruntime as ort
    directory.mkdir(parents=True, exist_ok=True)
    student.eval()
    tokenizer.save(str(directory / "tokenizer.json"))
    graphs = [
        ("encoder", student.encoder, torch.zeros(1, 12, 4, dtype=torch.long), {1: "length"}),
        ("sense", student.heads.sense, torch.zeros(2, 1024), {0: "points"}),
        ("attachment", student.heads.attachment, torch.zeros(3, 512), {0: "heads"}),
    ]
    with TemporaryDirectory() as tmp:
        for name, module, example, axes in graphs:
            path = Path(tmp) / (name + ".onnx")
            torch.onnx.export(module, example, str(path), opset_version=17, dynamo=False,
                              input_names=["input"], output_names=["output"],
                              dynamic_axes={"input": axes, "output": axes})
            with torch.no_grad():
                ref = module(example).numpy()
            actual = ort.InferenceSession(str(path), providers=["CPUExecutionProvider"]).run(
                None, {"input": example.numpy()})[0]
            error = abs(actual - ref).max()
            print(name, "FP32 最大误差", error, flush=True)
            if not error < 1e-4:
                raise ValueError(f"{name} 导出误差 {error}")
            quantize_dynamic(path, directory / path.name, weight_type=QuantType.QInt8,
                             op_types_to_quantize=["MatMul", "Gemm", "Gather"])
    manifest = dict(schema="readux.system1.rope8.v1", slots=slots, resolver_id=resolver,
                    sense_temperature=temperatures[0], attachment_temperature=temperatures[1])
    manifest.update(calibration or {})
    (directory / "manifest.json").write_text(json.dumps(manifest, indent=2), encoding="utf-8")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("checkpoint", type=Path)
    parser.add_argument("directory", type=Path)
    args = parser.parse_args()
    state = torch.load(args.checkpoint, map_location="cpu", weights_only=True)
    student = Student(state.get("size", 24000), state.get("modern"), eager=True)
    student.load_state_dict(state["student"])
    export(student, Tokenizer.from_str(state["tokenizer"]), state["slots"],
           state["temperatures"], state["resolver_id"], args.directory, state.get("calibration"))
