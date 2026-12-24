"""Can a task description reduce the surprisal of a path and snippet?"""
from hashlib import sha256
from pathlib import Path


HASHES = {
    'model.safetensors':'5b66dda379374855a85bdc74385458f671dfa71f3bc57000f02b16a0564a61b8',
    'config.json':'16ddad2bb062c0983ada7ff85f26431c4d7fab706b8944fa2b31993cbd9f7494',
    'tokenizer.json':'6a11a231ce2860049b57f098a6fa3c867e638c300c66d1024ce73bff6333ab7f',
}


class Surprise:
    def __init__(self,path):
        import torch
        from safetensors.torch import load_file
        from tokenizers import Tokenizer
        from transformers import CodeGenConfig, CodeGenForCausalLM
        root=Path(path)
        for f,h in HASHES.items():
            with (root/f).open('rb') as buf:
                x=sha256()
                for block in iter(lambda:buf.read(1048576),b''): x.update(block)
            if x.hexdigest()!=h: raise ValueError(f)
        self.tok=Tokenizer.from_file(str(root/'tokenizer.json'))
        cfg=CodeGenConfig.from_json_file(root/'config.json')
        model=CodeGenForCausalLM(cfg)
        state=load_file(root/'model.safetensors',device='cpu')
        mask=torch.ones((1,1,2048,2048),dtype=torch.uint8).tril()
        for i in range(cfg.n_layer):
            if not torch.equal(mask,state.pop(f'transformer.h.{i}.attn.causal_mask')):
                raise ValueError('mask')
        model.load_state_dict(state,strict=True)
        self.model=model.eval()
        self.score=torch.inference_mode()(self.score)
        self.tokens=0

    def nll(self,prefix,seq):
        import torch
        from torch.nn.functional import cross_entropy
        # All paths share the issue prefix. Right padding never affects earlier logits.
        first=self.model.transformer(input_ids=torch.tensor([prefix]),use_cache=True)
        self.tokens+=len(prefix)
        cache=first.past_key_values
        cache.batch_repeat_interleave(len(seq))
        n=max(map(len,seq))
        target=torch.tensor([t+[-100]*(n-len(t)) for t in seq])
        ctx=target[:,:-1].clamp_min(0)
        self.tokens+=ctx.numel()
        h=first.last_hidden_state[:,-1:].expand(len(seq),-1,-1)
        if n>1:
            h=torch.cat([h,self.model.transformer(input_ids=ctx,past_key_values=cache,use_cache=True).last_hidden_state],dim=1)
        logits=self.model.lm_head(h).float()
        return cross_entropy(logits.flatten(0,1),target.flatten(),reduction='none').reshape(target.shape).sum(1)

    def score(self,texts):
        import torch
        if len(texts)<2: return []
        intro=[50256]
        task=self.tok.encode('# Task: '+' '.join(texts[0].split())).ids[:128]
        head=self.tok.encode('\n# File:').ids
        seq=[self.tok.encode(' '+t).ids[:48] for t in texts[1:]]
        gain=self.nll(intro+head,seq)-self.nll(intro+task+head,seq)
        if not torch.isfinite(gain).all(): raise ValueError('surprisal')
        return (gain/torch.tensor([len(t)**.5 for t in seq])).tolist()
