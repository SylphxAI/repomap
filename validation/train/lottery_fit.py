"""Optimize expected decision reward on the Lattice captures (training only)."""
import argparse
from collections import Counter
from hashlib import sha256
import json
from pathlib import Path

import torch
from torch.nn import functional as F

from lattice_fit import Ranker, loss, read, screen, cf


SLOTS = 8


def log_polynomial(scores,mask):
    # Prefix i of degree k: choose one final element j <= i times
    # the prefix j-1 of degree k-1. Avoid backprop through -inf - -inf.
    absent = -1.e15
    x = scores.masked_fill(~mask,absent)
    prefix = torch.zeros_like(x)
    totals = [prefix[:,0]]
    for _ in range(SLOTS):
        sums = torch.logcumsumexp(x+prefix,dim=1)
        totals.append(sums[:,-1])
        prefix = F.pad(sums[:,:-1],(1,0),value=absent)
    return torch.stack(totals,1)


def reward(logits,y,valid,fractional):
    pos = y[:,:-1].bool() & valid
    left = pos[:,2:].sum(1)
    eligible = ((valid.sum(1)>10) & (pos.sum(1)==y[:,-1]) & (left>0) & (left<=SLOTS))
    if not eligible.any():
        return logits.sum()*0.
    a = left[eligible]
    s = logits[eligible,2:].double()
    v = valid[eligible,2:]
    p = pos[eligible,2:]
    joint = log_polynomial(s,p)+log_polynomial(s,v & ~p).flip(1)
    mass = joint.softmax(1)
    if fractional:
        return ((mass*torch.arange(SLOTS+1,device=s.device)).sum(1)/a).mean()
    return mass.gather(1,a.unsqueeze(1)).mean()


def fit(data,arm):
    x,m,_,valid,_ = data
    torch.manual_seed(3840)
    model = Ranker('joint')
    model.normalize(x,m,valid)
    opt = torch.optim.AdamW(model.parameters(),lr=.002)
    gen = torch.Generator().manual_seed(3840)
    for epoch in range(10):
        for ix in torch.randperm(len(x),generator=gen).split(32):
            a,b,c,v,y = (d[ix] for d in data)
            opt.zero_grad(set_to_none=True)
            logits = model(a,b,c,v)
            value = loss(logits,y[:,:-1],v)-reward(logits,y,v,arm=='fractional')
            if not torch.isfinite(value):
                raise ValueError('loss not finite')
            value.backward()
            opt.step()
        print(arm,epoch+1,flush=True)
    return model.eval()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('root',type=Path)
    parser.add_argument('out',type=Path)
    args = parser.parse_args()
    cf.src.check()
    torch.set_num_threads(4)
    torch.use_deterministic_algorithms(True)
    old = json.loads(Path('lattice/screen.json').read_bytes())
    held = old['held_indices']
    learn = old['fit_indices']
    report = {'fit_indices':learn,'held_indices':held,'digests':{
        str(i):sha256((args.root/f'{i}.data').read_bytes()).hexdigest() for i in range(len(cf.PINS))}}
    if report['digests']!=old['digests']:
        raise ValueError('Lattice inputs changed')
    data = read(args.root,learn)
    report['training'] = {'enrolled':sum(cf.EXPECTED[cf.PINS[i][0]][0] for i in learn),
                          'nonempty':len(data[0]),'files':int(data[3].sum())}
    models = {k:fit(data,k) for k in ('joint','fractional')}
    stats = Counter()
    for i in held:
        stats.update(screen(read(args.root,[i]),models))
        n,multi = cf.EXPECTED[cf.PINS[i][0]][:2]
        stats.update(projects=1,queries=n,multi=multi)
    report['held'] = stats
    args.out.write_text(json.dumps(report,indent=2,allow_nan=False)+'\n')


if __name__=='__main__':
    main()
