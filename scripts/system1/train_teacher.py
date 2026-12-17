"""第一轮义项训练。教师与学生沿用相同的候选顺序和验证集。"""
import argparse
from collections import Counter
from itertools import chain, islice
import json
from pathlib import Path
import random

import torch
from tokenizers import Tokenizer
from sklearn.metrics import f1_score

from dataset import rows, batches
from export import train_tokenizer, catalog_slots
from infer_teacher_soft import Teacher, DEVICE, prepare, forward


def index_slots(keys):
    result = {}
    for i, key in enumerate(keys):
        result.setdefault(key.split("::")[0], {})[key] = i
    return result


def option(row, idx):
    return row.point["options"][idx]["global_slot_key"]


def write(path, value):
    path.write_text(json.dumps(value, ensure_ascii=False, indent=2), encoding="utf-8")


def arguments(student=False):
    parser = argparse.ArgumentParser()
    parser.add_argument("data", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("--epochs", type=int, default=20 if student else 6)
    parser.add_argument("--lr", type=float, default=3e-4 if student else 2e-5)
    parser.add_argument("--batch", type=int, default=32)
    parser.add_argument("--resume", action="store_true")
    parser.add_argument("--validation", action="store_true", help="使用导出包中的独立验证集")
    if not student:
        parser.add_argument("--backbone", default="tohoku-nlp/bert-base-japanese-v3")
        parser.add_argument("--matcher", type=Path)
    args = parser.parse_args()
    args.out.mkdir(parents=True, exist_ok=True)
    torch.manual_seed(42)
    return args


@torch.no_grad()
def validate(model, teacher, validation, tokenizer, slots, batch):
    model.eval()
    gold, pred = [], []
    for chunk in batches(validation, batch):
        items = prepare(chunk, tokenizer, teacher)
        if not items:
            continue
        scores, _ = forward(model, items, slots, teacher is not None)
        for (row, *_), logits in zip(items, scores):
            gold.append(option(row, row.label))
            pred.append(option(row, logits.argmax().item()))
    if not gold:
        raise ValueError("验证或校准集没有可用的义项样本")
    return float(f1_score(gold, pred, average="macro"))


def mixture(labelled, unlabelled):
    # 按首轮约 1:16 的配额穿插监督样本。
    stream = iter(unlabelled)
    for row in labelled:
        yield from islice(stream, 16)
        yield row
    yield from stream


def train(args, model, state, student_loss=None):
    student = student_loss is not None
    name = "student" if student else "teacher"
    last = args.out / f"{name}_last.pt"
    if args.resume:
        saved = torch.load(last, map_location="cpu", weights_only=True)
        state.update(slots=saved["slots"], tokenizer=saved["tokenizer"])
        if "backbone" in saved:
            state["backbone"] = saved["backbone"]
    if not student:
        model = Teacher(state["backbone"])
    slots = index_slots(state["slots"])
    tokenizer = Tokenizer.from_str(state["tokenizer"])
    train_set = list(rows(args.data, "train", slots))
    validation = list(rows(args.data, "validation" if args.validation else "calibration", slots))
    if not train_set:
        raise ValueError("训练集为空")
    counts = Counter(option(r, r.label) for r in train_set)
    weights = {}
    for keys in slots.values():
        peak = max(counts[k] for k in keys)
        for k in keys:
            weights[k] = min(5., (peak / max(counts[k], 1)) ** .5)

    def weight(row):
        source = {"llm_verified": .9, "llm_synth": .6}.get(row.provenance, 1.)
        return weights[option(row, row.label)] * source

    model.to(DEVICE)
    optimizer = torch.optim.AdamW(model.parameters(), lr=args.lr)
    scheduler = torch.optim.lr_scheduler.CosineAnnealingLR(optimizer, args.epochs)
    start, best = 0, -1.
    if args.resume:
        model.load_state_dict(saved["model"])
        optimizer.load_state_dict(saved["optimizer"])
        scheduler.load_state_dict(saved["scheduler"])
        start, best = saved["epoch"], saved["best"]
        del saved
    for epoch in range(start, args.epochs):
        random.seed(42 + epoch)
        model.train()
        data = random.sample(train_set, len(train_set))
        if student:
            data = mixture(data, rows(args.data, "unlabeled_distill", slots))
        used = 0
        for chunk in batches(data, args.batch):
            optimizer.zero_grad(set_to_none=True)
            if student:
                losses = student_loss(chunk, tokenizer, slots, weight)
            else:
                items = prepare(chunk, tokenizer, model)
                if not items:
                    continue
                scores, _ = forward(model, items, slots, True)
                losses = []
                for (row, *_), logits in zip(items, scores):
                    ce = -logits.log_softmax(0)[row.label]
                    losses.append(weight(row) * (1 - (-ce).exp()).square() * ce)
            if losses:
                torch.stack(losses).mean().backward()
                torch.nn.utils.clip_grad_norm_(model.parameters(), 1.)
                optimizer.step()
                used += len(losses)
        if not used:
            raise ValueError("训练样本均超出输入范围")
        scheduler.step()
        score = validate(model, None if student else model, validation, tokenizer, slots, args.batch)
        print(name, epoch + 1, used, "macro_f1", round(score, 4), flush=True)
        if score > best:
            best = score
            state[name] = model.state_dict()
            torch.save(state, args.out / f"{name}_best.pt")
            write(args.out / f"{name}_eval.json", dict(epoch=epoch + 1, macro_f1=score))
        pending = last.with_suffix(".tmp")
        torch.save(dict(model=model.state_dict(), optimizer=optimizer.state_dict(),
                        scheduler=scheduler.state_dict(), best=best, epoch=epoch + 1,
                        backbone=state["backbone"], slots=state["slots"], tokenizer=state["tokenizer"]), pending)
        pending.replace(last)


if __name__ == "__main__":
    args = arguments()
    state = dict(backbone=args.backbone)
    if not args.resume:
        keys = catalog_slots(path=args.matcher)
        slots = index_slots(keys)
        surfaces = args.data / "surfaces.txt"
        if surfaces.exists():
            with surfaces.open(encoding="utf-8") as stream:
                tokenizer = train_tokenizer(line.rstrip("\r\n") for line in stream)
        else:
            data = chain(rows(args.data, "train", slots), rows(args.data, "unlabeled_distill", slots))
            tokenizer = train_tokenizer(islice((t["surface"] for r in data for t in r.sentence["tokens"]), 1000000))
        tokenizer.save(str(args.out / "tokenizer.json"))
        state.update(slots=keys, tokenizer=tokenizer.to_str())
    train(args, None, state)
