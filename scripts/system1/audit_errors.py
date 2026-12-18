"""列出高置信错误和准确率下降条目的混淆情况。"""
from collections import Counter,defaultdict
from dataset import option,write


def audit(out,data,result):
    errors,negative = [],[]
    confusion = defaultdict(Counter)
    for r,p,_ in data:
        if p is None:
            continue
        pred = int(p.argmax())
        drop = (result["entries"][r.category]["accuracy_gain"] or 0)<0
        if drop:
            confusion[r.category][option(r,r.label)+" → "+option(r,pred)] += 1
        if pred==r.label:
            continue
        item = dict(id=r.sample_id,text=r.sentence["sentence_text"],target=r.point["target_char_range"],
                    default=option(r,r.fallback) if r.fallback is not None else None,
                    gold=option(r,r.label),prediction=option(r,pred),rule_correct=r.label==r.fallback,
                    distribution={option(r,i):float(v) for i,v in enumerate(p)},
                    provenance=r.provenance,origin=r.origin)
        if p[pred]>=.85:
            errors.append(item)
        if drop:
            negative.append(item)
    write(out/"audit_errors.json",dict(high_confidence=errors,negative_gain=negative,confusion=confusion))
