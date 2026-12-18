"""冻结教师，每个分片只推理一次。"""
import json
import torch
from dataset import write
from infer_teacher_soft import Teacher, DEVICE, BF16, batches, move, forward
from train_teacher import arguments, load


@torch.inference_mode()
def main():
    args,meta = arguments("cache")
    out = args.out
    teacher = Teacher(meta["backbone"])
    teacher.load_state_dict(load(out/"teacher_best.pt")["teacher"])
    teacher.to(DEVICE).eval()
    if BF16:
        teacher.bfloat16()
    compact = args.align_mode=="point_span"
    (out/"cache_mode.txt").write_text(args.align_mode,encoding="utf8")
    audit = json.loads((out/"audit_rows.json").read_text("utf8"))
    suspects = []
    for split in ("train","pool"):
        anchors = not compact and split=="pool" and meta["route"]=="B"
        for file in meta["stats"][split]["files"]:
            rows = sorted(load(out/file),key=lambda r:len(r[2]))
            cache = []
            for b in batches(rows,args,True,shuffle=False):
                with torch.autocast(DEVICE,dtype=torch.bfloat16,enabled=BF16):
                    scores,w = forward(teacher,move(b),True,anchors,compact)
                counts = torch.bincount(b["pi"]).tolist()
                if split=="train":
                    prob = scores.softmax(1).cpu()
                    for p,dist in zip(b["p"].tolist(),prob):
                        label,idx = p[5:7]
                        k = int(dist.argmax())
                        if k!=label:
                            suspects.append(dict(audit[idx],prediction=meta["slots"][p[7+k]],
                                                 margin=float(dist[k]-dist[label])))
                targets = w.half().cpu().split(counts if compact else b["lengths"].tolist())
                for soft,target in zip(scores.half().cpu().split(counts),targets):
                    row = rows[len(cache)]
                    cache.append((*row[:2],None,None,row[4],soft,target,*row[5:]))
            torch.save(cache,out/("soft-"+file))
            print("教师缓存",file,len(rows),"句",flush=True)
    write(out/"teacher_review.json",sorted(suspects,key=lambda x:-x["margin"])[:50])


if __name__=="__main__":
    main()
