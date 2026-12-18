"""按实际词频裁剪日语 ModernBERT 的 Unigram 词表和嵌入。"""
from collections import Counter
import json
import torch
from torch import nn
from tokenizers import Tokenizer
from huggingface_hub import hf_hub_download
from transformers import AutoModel,ModernBertConfig,ModernBertModel


class ModernEncoder(nn.Module):
    def __init__(self,config):
        super().__init__()
        cfg = ModernBertConfig.from_dict(config)
        cfg._attn_implementation = "eager"
        cfg.reference_compile = False
        self.base = ModernBertModel(cfg)
        self.pos = nn.Embedding(16,32)
        self.dep = nn.Embedding(24,32)
        self.depth = nn.Embedding(5,8)
        self.structure = nn.Linear(72,256,bias=False)
        nn.init.zeros_(self.structure.weight)

    def forward(self,tokens,attn_mask=None):
        word,pos,dep,depth = tokens.unbind(-1)
        x = self.base.get_input_embeddings()(word)
        x = x+self.structure(torch.cat([self.pos(pos),self.dep(dep),self.depth(depth)],-1))
        return self.base(inputs_embeds=x,attention_mask=attn_mask).last_hidden_state


def prune(surfaces,size,meta,out):
    name = "sbintuitions/modernbert-ja-30m"
    # 直接使用发布的 Unigram 词表，保留原始编号和分词规则。
    tok = Tokenizer.from_file(hf_hub_download(name, "tokenizer.json"))
    spec = json.loads(tok.to_str())
    model = spec["model"]
    vocab = model["vocab"]
    cls_id, pad_id = tok.token_to_id("<cls>"), tok.token_to_id("<pad>")
    keep = {cls_id, pad_id, model["unk_id"]}
    keep.update(t["id"] for t in spec["added_tokens"] if t["special"])
    keep.update(i for i,(piece,_) in enumerate(vocab) if piece.startswith("<0x"))
    counts = Counter()
    for word,n in Counter(surfaces).items():
        for i in tok.encode(word,add_special_tokens=False).ids:
            counts[i] += n
    for i in sorted(range(len(vocab)),key=lambda i:-counts[i]):
        if len(keep)>=size:
            break
        keep.add(i)
    order = sorted(keep)
    remap = {v:i for i,v in enumerate(order)}
    model["vocab"] = [vocab[i] for i in order]
    model["unk_id"] = remap[model["unk_id"]]
    spec.update(added_tokens=[],post_processor=None,padding=None,truncation=None)
    tokenizer = Tokenizer.from_str(json.dumps(spec))
    base = AutoModel.from_pretrained(name,attn_implementation="eager")
    config = base.config.to_dict()
    config.update(vocab_size=len(order),pad_token_id=remap[pad_id])
    meta.update(cls_id=remap[cls_id],modern=config)
    enc = ModernEncoder(config)
    params = base.state_dict()
    params["embeddings.tok_embeddings.weight"] = base.get_input_embeddings().weight.detach()[order]
    enc.base.load_state_dict(params)
    torch.save(enc.state_dict(),out/"modern.pt")
    return tokenizer
