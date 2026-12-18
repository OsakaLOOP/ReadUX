"""按子词预算组批，共享句内全部裁决点的词素向量。"""
import random
from functools import partial
import torch
from torch import nn
from torch.nn.utils.rnn import pad_sequence
from torch.utils.data import DataLoader
from model import Heads

DEVICE = "cuda" if torch.cuda.is_available() else "cpu"
BF16 = DEVICE == "cuda" and torch.cuda.is_bf16_supported()
if DEVICE == "cuda":
    torch.set_float32_matmul_precision("high")


class Teacher(nn.Module):
    def __init__(self, name):
        super().__init__()
        from transformers import AutoModel
        self.encoder = AutoModel.from_pretrained(name)
        self.heads = Heads(self.encoder.config.hidden_size)


def collate(rows, teacher):
    offset = 2 if teacher else 0
    tokens = [r[offset] for r in rows]
    spans = [r[offset+1] for r in rows]
    points = [r[4] for r in rows]
    x = pad_sequence(tokens,batch_first=True)
    batch = torch.arange(len(rows))
    lengths = torch.tensor(list(map(len,spans)))
    wi = batch.repeat_interleave(lengths)
    pi = batch.repeat_interleave(torch.tensor(list(map(len,points))))
    p = torch.cat(points).long()
    p[:,:4] += (lengths.cumsum(0)-lengths)[pi,None]
    result = dict(x=x, mask=torch.arange(x.size(1)) < torch.tensor(list(map(len,tokens)))[:,None],
                  spans=torch.cat(spans).long(), wi=wi, pi=pi, p=p, lengths=lengths)
    if not teacher and len(rows[0]) > 5:
        result["soft"] = torch.cat([r[5] for r in rows])
        result["target"] = torch.cat([r[6] for r in rows])
    return result


def batches(data, args, teacher=False, labelled=None, shuffle=True, pre=False):
    if not pre and not teacher and len(data[0])>5 and data[0][6].ndim==3 and labelled and labelled[0][6].ndim==2:
        data = [(*r[:6],r[6][:,-1]) for r in data]
    size = args.batch
    budget = args.tokens
    offset = 2 if teacher else 0
    indices = sorted(range(len(data)),key=lambda i: len(data[i][offset])+(random.uniform(-4,4) if shuffle else 0))
    batches = []
    i = 0
    while i < len(indices):
        start = i
        longest = 0
        while i < len(indices):
            longest = max(longest,len(data[indices[i]][offset]))
            n = i-start+1
            reserve = max(1,round(n/7)) if labelled else 0
            if i > start and (n+reserve > size or (n+reserve)*(128 if labelled else longest) > budget):
                break
            i += 1
        batches.append(indices[start:i])
    if shuffle:
        random.shuffle(batches)
    if labelled:
        pool = []
        for batch in batches:
            for _ in range(max(1,round(len(batch)/7))):
                if not pool:
                    pool = random.sample(range(len(labelled)),len(labelled))
                batch.append(len(data)+pool.pop())
        data = data + labelled
    return DataLoader(data,batch_sampler=batches,collate_fn=partial(collate,teacher=teacher),
                      num_workers=args.workers,pin_memory=DEVICE=="cuda")


def move(batch):
    return {k:v.to(DEVICE,non_blocking=True) for k,v in batch.items()}


def words(hidden,b):
    sums = nn.functional.pad(hidden.float().cumsum(1),(0,0,1,0))
    a,z = b["spans"].T
    return (sums[b["wi"],z]-sums[b["wi"],a])/(z-a)[:,None]


def features(w,cls,b):
    sums = nn.functional.pad(w.cumsum(0),(0,0,1,0))
    a,z,c,d,has = b["p"][:,:5].T
    dep = (sums[z]-sums[a])/(z-a)[:,None]
    head = (sums[d]-sums[c])/(d-c)[:,None]
    return dep,torch.where(has[:,None].bool(),head,cls),cls


def forward(model,b,teacher=False,anchors=False,compact=False):
    if teacher:
        result = model.encoder(input_ids=b["x"],attention_mask=b["mask"],output_hidden_states=anchors)
        h = result.last_hidden_state
    else:
        h = model.encoder(b["x"],b["mask"])
    w = words(h,b)
    d,t,cls = features(w,h[:,0].float()[b["pi"]],b)
    logits = model.heads.sense(torch.cat((d,t,d*t,cls),-1)).float()
    legal = b["p"][:,7:]
    scores = logits.gather(1,legal.clamp_min(0)).masked_fill(legal<0,-1e4)
    if compact:
        w = torch.stack((d,t,cls),1)
    elif anchors:
        w = torch.stack([words(result.hidden_states[i],b) for i in (4,8)]+[w],1)
    return scores,w
