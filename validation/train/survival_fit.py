"""Maximize probability of covering every edited file in a limited budget."""
import argparse
from collections import Counter
from hashlib import sha256
import json
from pathlib import Path

import torch
from torch.nn.functional import pad

import perturb_fit as pf
from sets_fit import symmetric, MAX_FILES


def action_loss(logits,valid,y):
    g = y[:,:-1].bool() & valid
    informative = ((valid.sum(1)>10) & (g.sum(1)==y[:,-1]) & g[:,2:].any(1)
                   & (g[:,2:].sum(1)<=MAX_FILES))
    if not informative.any():
        return None
    edits = g[informative,2:]
    v = valid[informative,2:]
    a = logits[informative,2:].double().clamp(-25.,25.)
    a = a - a.masked_fill(~v,-25.).amax(1,keepdim=True)
    w = a.exp()*v
    e = symmetric(torch.stack([w,w*~edits],dim=1))
    log_total = e[:,0,-1].log()
    r = MAX_FILES-edits.sum(1,keepdim=True)
    log_extra = pad(e[:,1],(1,0),value=1.).gather(1,r).squeeze(1).log()
    return (log_total-(a*edits).sum(1)-log_extra).mean()


def fit(data):
    torch.manual_seed(3840)
    model = pf.Model(False)
    model.base.normalize(data[0],data[1],data[3])
    opt = torch.optim.AdamW(model.parameters(),lr=.002)
    gen = torch.Generator().manual_seed(3840)
    for epoch in range(10):
        for ix in torch.randperm(len(data[0]),generator=gen).split(32):
            x,m,z,v,y,p = (a[ix] for a in data)
            opt.zero_grad(set_to_none=True)
            value = action_loss(model(x,m,z,v,p),v,y)
            if value is None:
                continue
            if not torch.isfinite(value) or value < -1e-10:
                raise ValueError('loss')
            value.backward()
            opt.step()
        print('survival',epoch+1,flush=True)
    return model.eval()


def main():
    p = argparse.ArgumentParser(description=__doc__)
    for name in ['lattice','root','out']:
        p.add_argument(name,type=Path)
    args = p.parse_args()
    torch.set_num_threads(4)
    torch.use_deterministic_algorithms(True)
    for tag in ('lattice','perturb'):
        ref = json.loads(Path(tag+'/screen.json').read_bytes())
        root = getattr(args, 'root' if tag=='perturb' else 'lattice')
        for i in range(23):
            if sha256((root/f'{i}.data').read_bytes()).hexdigest()!=ref['digests'][str(i)]:
                raise ValueError(f'{tag} drift')
    train,held = ref['fit_indices'],ref['held_indices']
    data = pf.load(args,train)
    models = dict(full=fit(data),perturb=pf.fit(data,False))
    c = Counter()
    for i in held:
        counts = pf.screen(pf.load(args,[i]),models)
        n,multi = pf.lf.cf.EXPECTED[pf.lf.cf.PINS[i][0]][:2]
        wins,losses = counts['perturb_wins'],counts['perturb_losses']
        c.update(counts)
        c.update(queries=n,multi=multi,projects=1,
                 perturb_better=int(wins>losses),perturb_worse=int(wins<losses))
    for metric in ('multi10','all10'):
        if c['perturb_'+metric]!=ref['held']['full_'+metric]:
            raise ValueError('control drift')
    result = dict(fit_indices=train,held_indices=held,held=c)
    args.out.write_text(json.dumps(result,indent=2,allow_nan=False)+'\n')


if __name__=='__main__':
    main()
