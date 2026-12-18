"""教师、表征预训练和任务蒸馏共用训练调度与轨迹记录。"""
import argparse
from collections import Counter
import json
import math
from pathlib import Path
import random
from time import perf_counter

import torch
import torch.nn.functional as F
from sklearn.metrics import f1_score
from dataset import write
from infer_teacher_soft import Teacher, DEVICE, BF16, batches, move, forward, words
from model import Student


def arguments(name):
    teacher = name == "teacher"
    p = argparse.ArgumentParser()
    p.add_argument("data",type=Path)
    p.add_argument("out",type=Path)
    p.add_argument("--batch",type=int,default=192 if teacher else 384)
    p.add_argument("--tokens",type=int,default=16384 if teacher else 32768)
    p.add_argument("--workers",type=int,default=0)
    p.add_argument("--epochs",type=int,default={"teacher":6,"student":20,"pretrain":3,"cache":1}[name])
    p.add_argument("--lr",type=float)
    p.add_argument("--focal-gamma",type=float,default=0.)
    p.add_argument("--temperature",type=float,default=2.)
    p.add_argument("--kl",type=float,default=1.)
    p.add_argument("--align",type=float,default=.2)
    p.add_argument("--supervision",type=float,default=.8)
    p.add_argument("--compile",action="store_true")
    p.add_argument("--resume",action="store_true")
    p.add_argument("--save-resume",type=int,default=0)
    p.add_argument("--log-every",type=int,default=10)
    p.add_argument("--align-mode",choices=["full_words","point_span"],default="full_words")
    args = p.parse_args()
    torch.manual_seed(42)
    meta = json.loads((args.out/"corpus.json").read_text("utf8"))
    return args,meta


def load(path):
    return torch.load(path,map_location="cpu",mmap=True,weights_only=True)


def optimizer(model,lr,head_lr):
    embed = {m.weight for m in model.modules() if isinstance(m,torch.nn.Embedding)}
    groups = {}
    for name,param in model.named_parameters():
        if param.requires_grad:
            rate = lr if name.startswith("encoder.") and ".structure." not in name else head_lr
            decay = 0. if param.ndim == 1 or param in embed else .01
            groups.setdefault((rate,decay),[]).append(param)
    return torch.optim.AdamW([dict(params=v,lr=r,weight_decay=d) for (r,d),v in groups.items()],
                             fused=DEVICE=="cuda")


def weights(rows,keys):
    counts = Counter(r["gold"] for r in rows)
    manual = Counter(r["category"] for r in rows if r["origin"]=="manual")
    total = Counter(r["category"] for r in rows)
    peaks = {k:max(n for s,n in counts.items() if s.split("::")[0]==k) for k in total}
    result = {}
    for key,n in counts.items():
        k = key.split("::")[0]
        result[key] = 1. if manual[k] > .2*total[k] else min(1.5,(peaks[k]/n)**.25)
    return result


@torch.no_grad()
def validate(model,data,args,teacher):
    model.eval()
    results = []
    for batch in batches(data,args,teacher,shuffle=False):
        b = move(batch)
        with torch.autocast(DEVICE,dtype=torch.bfloat16,enabled=BF16):
            scores,_ = forward(model,b,teacher)
        p = b["p"]
        pred = scores.argmax(1)
        y = p[:,5]
        legal = p[:,7:]
        results.append(torch.stack([legal.gather(1,i[:,None]).flatten() for i in (y,pred)]+
                                   [F.cross_entropy(scores,y,reduction="none")],1))
    gold,pred,loss = torch.cat(results).cpu().numpy().T
    return dict(macro_f1_supported=float(f1_score(gold,pred,labels=sorted(set(gold)),average="macro")),
                macro_f1_all=float(f1_score(gold,pred,average="macro")),
                accuracy=float((gold==pred).mean()),validation_loss=float(loss.mean()))


def alignment(model,w,b,compact):
    target = b["target"].float()
    if not compact and target.ndim == 3:
        target = target[:,-1]
    loss = 1-F.cosine_similarity(w,model.projection(target).float(),dim=-1)
    if compact:
        loss = loss.mean(1)
        index = b["pi"]
        counts = torch.zeros_like(b["lengths"]).scatter_add_(0,index,torch.ones_like(index))
    else:
        index,counts = b["wi"],b["lengths"]
    return (loss/counts[index]).sum()/len(counts)


def objective(model,b,args,name,quality,classes,compact):
    if name == "pretrain":
        states = model.encoder(b["x"],b["mask"],anchors=True)
        target = b["target"].float()
        pairs = zip(states,target.unbind(1)) if target.ndim==3 else [(states[-1],target)]
        losses = []
        for h,t in pairs:
            a,z = words(h,b),model.projection(t).float()
            loss = 1-F.cosine_similarity(a,z)+F.smooth_l1_loss(a,z,reduction="none").mean(1)
            losses.append((loss/b["lengths"][b["wi"]]).sum()/len(b["lengths"]))
        return {"representation":torch.stack(losses).mean()}
    scores,w = forward(model,b,name=="teacher",compact=compact)
    p = b["p"]
    y = p[:,5]
    ce = F.cross_entropy(scores,y,ignore_index=-1,reduction="none")
    if name=="teacher":
        return {"ce":(ce*(1-(-ce).exp()).pow(args.focal_gamma)*classes[p[:,6]]*quality[p[:,6]]).mean()}
    t = args.temperature
    kl = F.kl_div((scores/t).log_softmax(1),(b["soft"].float()/t).softmax(1),reduction="batchmean")
    return dict(kl=args.kl*t*t*kl,align=args.align*alignment(model,w,b,compact),
                supervision=args.supervision*(ce*quality[p[:,6]]).sum()/(y>=0).sum().clamp_min(1))


def train(name):
    args,meta = arguments(name)
    teacher,pre = name=="teacher",name=="pretrain"
    out = args.out
    shared = out.parent if meta.get("shared") else out
    stats = meta["stats"]
    pool = stats["pool"]["files"] if not teacher else []
    compact = not teacher and (shared/"cache_mode.txt").read_text("utf8")=="point_span"
    if pre and (not pool or compact or meta["modern"]):
        print("当前配置直接进入任务蒸馏")
        return
    # 复用分片索引，词素向量由操作系统按需映射。
    shards = {}
    def read(files,cached=False):
        result = []
        for f in files:
            path = shared/(("soft-" if cached else "")+f)
            if path not in shards:
                items = load(path)
                if meta.get("shared"):
                    items = [(r[-2],r[-1][:len(r[1])],*r[2:-2]) for r in items]
                else:
                    items = [r[:7 if cached else 5] for r in items]
                shards[path] = items
            result.extend(shards[path])
        return result
    labelled = read(stats["train"]["files"],not teacher)
    val = read(stats["val"]["files"])
    if not labelled or not val:
        raise ValueError("训练和校准均需有效裁决点，先导数据请使用先导验证模式")
    audit = json.loads((shared/"audit_rows.json").read_text("utf8"))
    rows = audit[:stats["train"]["points"]]
    class_map = weights(rows,meta["slots"])
    classes = torch.tensor([class_map[r["gold"]] for r in rows],device=DEVICE)
    quality = torch.tensor([.6 if r["provenance"]=="llm_synth" else 1. for r in rows],device=DEVICE)
    if teacher:
        model = Teacher(meta["backbone"])
        write(out/"weights.json",dict(classes=class_map,source={"reviewed":1.,"llm_synth":.6}))
    else:
        model = Student(meta["size"],meta["modern"])
        model.projection = torch.nn.Linear(768,256)
        if meta["modern"]:
            model.encoder.load_state_dict(load(out/"modern.pt"))
        elif not pre and pool and not compact and (out/"pretrain_best.pt").exists():
            model.load_state_dict(load(out/"pretrain_best.pt")["pretrain"])
    model.heads.attachment.requires_grad_(False)
    model.to(DEVICE)
    opt = optimizer(model,args.lr or (3e-5 if teacher else 7e-5 if meta["modern"] else 2e-4),
                    3e-4 if teacher else 5e-4)
    last = out/f"{name}_last.pt"
    start,best = 0,-float("inf")
    if args.resume:
        saved = load(last)
        start,best = saved["epoch"],saved["best"]
        model.load_state_dict(saved["model"])
        opt.load_state_dict(saved["optimizer"])
    if args.compile and DEVICE=="cuda" and not teacher:
        model.encoder.compile(dynamic=True)
    rates = [g.get("initial_lr",g["lr"]) for g in opt.param_groups]
    for group,rate in zip(opt.param_groups,rates):
        group["initial_lr"] = rate
    print(name,DEVICE,"BF16",BF16,"参数",sum(p.numel() for p in model.parameters()),vars(args),flush=True)
    trace = out/f"{name}_trace.jsonl"
    with trace.open("a" if args.resume else "w",encoding="utf8") as log:
        def record(event):
            print(name," ".join(f"{k}={v:.5g}" if isinstance(v,float) else f"{k}={v}" for k,v in event.items()),flush=True)
            print(json.dumps(event),file=log,flush=True)
        for epoch in range(start,args.epochs):
            random.seed(42+epoch)
            torch.manual_seed(42+epoch)
            pool.sort()
            random.shuffle(pool)
            model.train()
            begin = perf_counter()
            sums = {}
            steps = seen = points = 0
            for j,f in enumerate(pool or [None]):
                data = read([f],True) if f else labelled
                loader = batches(data,args,teacher,labelled if f and not pre else None,pre=pre)
                for i,batch in enumerate(loader):
                    progress = (epoch+(j+(i+1)/len(loader))/max(1,len(pool)))/args.epochs
                    scale = progress/.09 if progress<.09 else .525+.475*math.cos(math.pi*(progress-.09)/.91)
                    for g,lr in zip(opt.param_groups,rates):
                        g["lr"] = lr*scale
                    b = move(batch)
                    opt.zero_grad(set_to_none=True)
                    with torch.autocast(DEVICE,dtype=torch.bfloat16,enabled=BF16):
                        parts = objective(model,b,args,name,quality,classes,compact)
                        loss = sum(parts.values())
                    loss.backward()
                    norm = torch.nn.utils.clip_grad_norm_(model.parameters(),1.)
                    opt.step()
                    steps += 1
                    seen += len(b["x"])
                    points += len(b["p"])
                    for k,v in dict(parts,loss=loss,grad_norm=norm).items():
                        sums[k] = sums.get(k,0)+v.detach()
                    if steps==1 or steps%args.log_every==0:
                        record(dict(epoch=epoch+1,step=steps,progress=progress,lr=rates[0]*scale,
                                    loss=float(loss.detach()),sentences=seen,points=points,
                                    sentences_s=seen/(perf_counter()-begin)))
            metrics = {k:float(v)/steps for k,v in sums.items()}
            if not pre:
                metrics.update(validate(model,val,args,teacher))
            score = -metrics["loss"] if pre else metrics["macro_f1_supported"]
            improved = score>best
            event = dict(epoch=epoch+1,steps=steps,seconds=perf_counter()-begin,points=points,
                         sentences=seen,best=improved,**metrics)
            record(event)
            if improved:
                best = score
                state = {name:model.state_dict()}
                if name=="student":
                    state.update(meta,tokenizer=(out/"tokenizer.json").read_text("utf8"))
                    state[name] = {k:v for k,v in state[name].items() if not k.startswith("projection.")}
                torch.save(state,out/f"{name}_best.pt")
                write(out/f"{name}_eval.json",event)
            if args.save_resume and (epoch+1)%args.save_resume==0:
                torch.save(dict(model=model.state_dict(),optimizer=opt.state_dict(),epoch=epoch+1,best=best),last)


if __name__=="__main__":
    train("teacher")
