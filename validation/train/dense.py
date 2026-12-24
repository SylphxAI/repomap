"""Data-only CodeT5+ path witness. No Hub client, pickle, or remote model code."""
from hashlib import sha256
from pathlib import Path
import re


HASHES = {
    'model.safetensors':'dd27e15ae2bd6267ba96978ba31bca8b7999640c865bd2ab9bfc956768047f50',
    'config.json':'73ed2be0ac9917b56dca4df2b82b7c5c457ead20dac77c510f153d70c19aec5a',
    'tokenizer.json':'8bcd9c99778a81a78d60e0b0049a7304919d49c8d592067e4ecf18c453785a1a',
}


class Encoder:
    def __init__(self, path):
        import torch
        from safetensors.torch import load_file
        from tokenizers import Tokenizer
        from transformers import T5Config, T5EncoderModel
        self.encode = torch.inference_mode()(self.encode)
        path = Path(path)
        for f, h in HASHES.items():
            if sha256((path/f).read_bytes()).hexdigest() != h:
                raise ValueError(f)
        self.tok = Tokenizer.from_file(str(path/'tokenizer.json'))
        self.tok.enable_truncation(max_length=128)
        self.tok.enable_padding(pad_id=0,pad_token='<pad>')
        cfg = T5Config.from_json_file(path/'config.json')
        cfg.use_cache=False
        with torch.device('meta'):
            self.encoder = T5EncoderModel(cfg)
        state = load_file(path/'model.safetensors', device='cpu')
        self.w, self.b = state.pop('proj.weight'),state.pop('proj.bias')
        state['shared.weight'] = state['encoder.embed_tokens.weight']
        self.encoder.load_state_dict(state, strict=True, assign=True)
        self.encoder.eval()
        self.cache = {}
        self.tokens = 0

    def encode(self, texts):
        import torch
        keys = [sha256(t.encode()).digest() for t in texts]
        unseen = {k:t for k,t in zip(keys,texts) if k not in self.cache}
        ids = list(unseen)
        for i in range(0,len(ids),24):
            batch = ids[i:i+24]
            seq = self.tok.encode_batch([unseen[k] for k in batch])
            self.tokens += sum(sum(t.attention_mask) for t in seq)
            result = self.encoder(input_ids=torch.tensor([t.ids for t in seq]),
                                  attention_mask=torch.tensor([t.attention_mask for t in seq]))
            y = torch.nn.functional.linear(result.last_hidden_state[:,0,:],self.w,self.b)
            vecs = torch.nn.functional.normalize(y,dim=-1)
            if not torch.isfinite(vecs).all() or vecs.shape != (len(batch),256):
                raise ValueError('bad embedding')
            self.cache.update(zip(batch,vecs.unbind()))
        return torch.stack([self.cache[k] for k in keys])


def inputs(query,spans,files):
    snippets = {}
    for s in spans:
        p = s['path']
        if p in snippets: continue
        lines = files[p].decode(errors='replace').split('\n')
        start = max(0,s['start']-1)
        owner = s.get('owner')
        # Put the declaration back into the passage without the whole body.
        first = lines[owner[0]-1:owner[0]] if owner and 1 <= owner[0] <= start else []
        excerpt = first + lines[start:start+32]
        snippets[p] = p[-100:]+'\n'+re.sub(r'[ \t]+',' ','\n'.join(excerpt)[:1800])
        if len(snippets)==24: break
    return [query[:3000],*snippets.values()],list(snippets)


def order(scores):
    """Use at most two tail outliers to challenge the two least supported slots."""
    if len(scores)<=10: return list(range(len(scores)))
    center = sum(scores)/len(scores)
    sd = max(1e-5,(sum((s-center)**2 for s in scores)/len(scores))**0.5)
    z = [min(3.,max(-3.,(s-center)/sd)) for s in scores]
    utility = [a-0.18*abs(i-9) if i>=10 else a+0.18*(9-i) for i,a in enumerate(z)]
    keep = list(range(10))
    for i in sorted(range(10,len(scores)),key=lambda i:-utility[i])[:2]:
        if z[i]<1.:continue
        j = min((k for k in keep if 5<=k<10),key=lambda k:(utility[k],-k))
        if utility[i] > utility[j]:
            keep.remove(j)
            keep.append(i)
    return keep
