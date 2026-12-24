"""Training-only screen. Count independent candidate sets rather than terms."""
import argparse
from collections import Counter
from hashlib import sha256
import json
from pathlib import Path

import torch
import lattice_fit as f


def matches(z,valid):
    return ((z[...,11]>0)|(z[...,f.NX]>0)) & valid[...,None]


def votes(hit,placebo=False):
    count = hit.sum(1)
    x = hit.float()
    prod = x.transpose(1,2) @ x
    total = prod.square()/(count[:,:,None]*count[:,None,:]).clamp(min=1)
    raw = (count>0)/total.sum(2).clamp(min=1.)
    budget = (count>0).sum(1)
    used = raw.sum(1)
    high = (budget>0)&(used*2<=budget)
    if placebo:
        bucket = count.float().log2().floor()
        same = bucket[:,:,None]==bucket[:,None,:]
        # Among peers at the same frequency scale rotate by ceil(size/2).
        ranks = same.cumsum(-1)-1
        start = ranks.diagonal(dim1=1,dim2=2)
        n = same.sum(-1)
        selected = (start+(n+1)//2)%n
        raw = (raw[:,None,:]*(same & (ranks==selected[:,:,None]))).sum(2)
    weight = raw*(budget/used.clamp(min=1.))[:,None]
    return weight,high


class Ranker(f.Ranker):
    def __init__(self,placebo):
        super().__init__('joint')
        self.placebo = placebo

    def matches(self,z,valid):
        present = matches(z,valid)
        weight,_ = votes(present,self.placebo)
        ok = present.unsqueeze(-1)
        state = self.project(z.float()/255.) * ok
        peak = state.amax(1,keepdim=True)
        mean = state.sum(1,keepdim=True)/valid.sum(1).clamp(min=1)[:,None,None,None]
        compared = self.compare(torch.cat([state,peak-state,state-mean],3))*ok
        return torch.cat([(compared*weight[:,None,:,None]).sum(2),compared.amax(2)],2)


def fit(data,placebo):
    torch.manual_seed(3840)
    model = Ranker(placebo)
    x,m,_,valid,_ = data
    model.normalize(x,m,valid)
    opt = torch.optim.AdamW(model.parameters(),lr=.002)
    gen = torch.Generator().manual_seed(3840)
    for epoch in range(10):
        for ix in torch.randperm(len(x),generator=gen).split(32):
            a,b,c,v,y = (d[ix] for d in data)
            opt.zero_grad(set_to_none=True)
            loss = f.loss(model(a,b,c,v),y[:,:-1],v)
            if not torch.isfinite(loss):
                raise ValueError('loss not finite')
            loss.backward()
            opt.step()
        print('placebo' if placebo else 'votes',epoch+1,flush=True)
    return model.eval()


@torch.inference_mode()
def screen(data,n,models):
    stats = f.screen(data,models)
    if stats['nonempty']>n:
        raise ValueError('sample drift')
    stats.update(low=n-stats['nonempty'])
    for x,m,z,v,y in zip(*(d.split(32) for d in data),strict=True):
        def hit(model):
            chosen = f.order(model(x,m,z,v),v)
            return (y[:,:-1]*v).gather(1,chosen).sum(1)==y[:,-1]
        _,high = votes(matches(z,v))
        a,b = hit(models['joint']),hit(models['original'])
        for name,group in [('high',high),('low',~high)]:
            stats[name] += int(group.sum())
            stats[name+'_wins'] += int((group & a & ~b).sum())
            stats[name+'_losses'] += int((group & ~a & b).sum())
    return stats


def gate(s):
    if (s['queries'],s['multi'],s['native_all10'],s['native_multi10'],s['original_all10'],
        s['original_multi10'])!=(1922,661,1108,191,1196,225):
        raise ValueError('split or outcome drift')
    if s['high']+s['low']!=s['queries'] or any(
            s['high_'+k]+s['low_'+k]!=s['original_'+k] for k in ('wins','losses')):
        raise ValueError('stratum error')
    return (s['joint_all10']>max(1223,s['placebo_all10']) and
            s['joint_multi10']>max(229,s['placebo_multi10']) and
            s['native_better']>s['native_worse'] and min(s['high'],s['low'])>0 and
            (s['high_wins']-s['high_losses'])*s['low']>(s['low_wins']-s['low_losses'])*s['high'])


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('root',type=Path)
    p.add_argument('out',type=Path)
    args = p.parse_args()
    f.cf.src.check()
    torch.set_num_threads(4)
    torch.use_deterministic_algorithms(True)
    baseline = json.loads(Path('lattice/screen.json').read_bytes())
    indices = range(len(f.cf.PINS))
    if {str(i):sha256((args.root/f'{i}.data').read_bytes()).hexdigest()
            for i in indices}!=baseline['digests']:
        raise ValueError('input drift')
    data = f.read(args.root,baseline['fit_indices'])
    models = {'joint':fit(data,False),'placebo':fit(data,True),'original':f.fit(data,'joint')}
    s = Counter()
    for i in baseline['held_indices']:
        n,multi = f.cf.EXPECTED[f.cf.PINS[i][0]][:2]
        s.update(screen(f.read(args.root,[i]),n,models))
        s.update(projects=1,queries=n,multi=multi)
    report = {'inputs':sha256(Path('lattice/screen.json').read_bytes()).hexdigest(),
              'held':s,'pass':gate(s)}
    with args.out.open('x') as out:
        print(json.dumps(report,indent=2,allow_nan=False),file=out)


if __name__=='__main__':
    main()
