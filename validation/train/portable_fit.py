"""Equalize exposure and test one-step cross-project transfer."""
import argparse
from collections import Counter
from hashlib import sha256
import json
from pathlib import Path

import torch
from torch.func import functional_call

from lattice_fit import Ranker, loss, read, screen, cf


def batches(sizes,gen):
    n = 0
    ranges = []
    for size in sizes:
        if size:
            ranges.append((n,n+size))
        n += size
    if len(ranges)<2:
        raise ValueError('need two training projects')
    for _ in range((n+31)//32):
        i,j = torch.randperm(len(ranges),generator=gen)[:2].tolist()
        yield tuple(torch.randint(*ranges[k],(16,),generator=gen) for k in (i,j))


def update(model,evaluate,indices,meta):
    """Set .grad, without perturbing underlying weights or AdamW state."""
    params = dict(model.named_parameters())
    i,j = indices
    def grads(ix,point):
        cost = evaluate(ix,point)
        if not torch.isfinite(cost):
            raise ValueError('loss not finite')
        return torch.autograd.grad(cost,tuple(point.values()))
    a = grads(i,params)
    if meta:
        norm = torch.linalg.vector_norm(torch.stack([x.norm() for x in a]))
        step = .05/norm.clamp(min=1)
        point = {k:(p-step*g).detach().requires_grad_() for (k,p),g in zip(params.items(),a,strict=True)}
    else:
        point = params
    b = grads(j,point)
    for p,x,y in zip(params.values(),a,b,strict=True):
        p.grad = (x+y)*.5


def fit(data,sizes,meta):
    x,m,_,valid,_ = data
    assert sum(sizes)==len(x)
    torch.manual_seed(3840)
    model = Ranker('joint')
    model.normalize(x,m,valid)
    opt = torch.optim.AdamW(model.parameters(),lr=.002)
    gen = torch.Generator().manual_seed(3840)
    def evaluate(ix,point):
        a,b,c,v,y = (d[ix] for d in data)
        pred = functional_call(model,point,(a,b,c,v))
        return loss(pred,y[:,:-1],v)
    for epoch in range(10):
        for pair in batches(sizes,gen):
            opt.zero_grad(set_to_none=True)
            update(model,evaluate,pair,meta)
            opt.step()
        print('transfer' if meta else 'balanced',epoch+1,flush=True)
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
    blocks = [read(args.root,[i]) for i in learn]
    sizes = [len(d[0]) for d in blocks]
    data = tuple(torch.cat(t) for t in zip(*blocks,strict=True))
    del blocks
    report['training'] = {'enrolled':sum(cf.EXPECTED[cf.PINS[i][0]][0] for i in learn),
                          'nonempty':len(data[0]),'files':int(data[3].sum())}
    models = {k:fit(data,sizes,k=="joint") for k in ("joint","balanced")}
    stats = Counter()
    for i in held:
        stats.update(screen(read(args.root,[i]),models))
        n,multi = cf.EXPECTED[cf.PINS[i][0]][:2]
        stats.update(projects=1,queries=n,multi=multi)
    report['held'] = stats
    args.out.write_text(json.dumps(report,indent=2,allow_nan=False)+'\n')


if __name__=='__main__':
    main()
