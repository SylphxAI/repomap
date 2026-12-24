"""Paired pretraining experiment. See REPRO.md for the frozen decision rule."""
import argparse
from collections import Counter
from hashlib import sha256
import json
from pathlib import Path

import numpy as np
import torch
import lattice_fit as lf


def load_pairs(directory, indices):
    meta = {i:json.loads((directory/f'{i}.json').read_bytes()) for i in indices}
    data = lf.allocate(sum(2*n for n,_,_ in meta.values()))
    x,m,z,v,y = data
    j = 0
    for i,(n,multi,_) in meta.items():
        path = directory/f'{i}.data'
        with path.open('rb') as f:
            start = j
            for _ in range(2*n):
                a,b,c,d = [np.load(f,allow_pickle=False) for _ in range(4)]
                r = len(a)
                k = min(r,lf.LEADS)
                if (not 0<r<=lf.SLOTS or a.shape!=(r,lf.NODE) or b.shape!=(r,k,lf.EDGE)
                    or c.shape!=(r,lf.WORDS,lf.DM) or c.dtype!=np.uint8
                    or not np.isfinite(a).all() or not np.isfinite(b).all()
                    or d.shape!=(r+1,) or not np.isin(d[:-1],[0,1]).all()
                    or not 1<=d[-1]<=9 or d[:-1].sum()>d[-1]):
                    raise ValueError('input drift')
                x[j,:r],m[j,:r,:k],z[j,:r] = a,b,c
                v[j,:r] = True
                y[j,:r],y[j,-1] = d[:-1],d[-1]
                j += 1
            if (f.read(1) or not np.array_equal(y[start:j:2,-1],y[start+1:j:2,-1])
                    or (y[start:j:2,-1]>1).sum()!=multi):
                raise ValueError('pair drift')
    return [tuple(torch.from_numpy(t[arm::2]) for t in data) for arm in (0,1)],meta


def train(model,slates,epochs,phase):
    opt = torch.optim.AdamW(model.parameters(),lr=.002)
    gen = torch.Generator().manual_seed(3840)
    for epoch in range(epochs):
        for ix in torch.randperm(len(slates[0]),generator=gen).split(32):
            a,b,c,v,y = (d[ix] for d in slates)
            opt.zero_grad(set_to_none=True)
            value = lf.loss(model(a,b,c,v),y[:,:-1],v)
            if not torch.isfinite(value):
                raise ValueError('loss not finite')
            value.backward()
            opt.step()
        print(phase,epoch+1,flush=True)


def fit(real,synthetic):
    torch.manual_seed(3840)
    model = lf.Ranker('joint')
    model.normalize(real[0],real[1],real[3])
    train(model,synthetic,3,'pretrain')
    train(model,real,10,'finetune')
    return model.eval()


def passed(c):
    return ((c['joint_all10']-c['native_all10'])*20>=c['queries']
            and c['native_better']>c['native_worse']
            and all(c['joint_'+measure]>max(c[k+'_'+measure] for k in ('native','subject','lattice','sets'))
                    for measure in ('all10','multi10')))


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('real',type=Path)
    p.add_argument('synthetic',type=Path)
    p.add_argument('out',type=Path)
    args = p.parse_args()
    lf.cf.src.check()
    torch.set_num_threads(4)
    torch.use_deterministic_algorithms(True)
    control = json.loads(Path('lattice/screen.json').read_bytes())
    learn,held = (control[k+'_indices'] for k in ('fit','held'))
    if learn!=[i for i in range(len(lf.cf.PINS)) if i%4!=1] or held!=list(range(1,23,4)):
        raise ValueError('split drift')
    for i in learn+held:
        if sha256((args.real/f'{i}.data').read_bytes()).hexdigest()!=control['digests'][str(i)]:
            raise ValueError('real slate drift')
    data = lf.read(args.real,learn)
    (subject,joint),meta = load_pairs(args.synthetic,learn)
    report = {'fit_indices':learn,'held_indices':held,'pairs':meta,'n':len(subject[0]),
              'slate_sha256':{i:sha256((args.synthetic/f'{i}.data').read_bytes()).hexdigest() for i in learn}}
    print('pairs',report['n'],flush=True)
    models = {'joint':fit(data,joint),'subject':fit(data,subject)}
    stats = Counter()
    for i in held:
        stats.update(lf.screen(lf.read(args.real,[i]),models))
        n,multi = lf.cf.EXPECTED[lf.cf.PINS[i][0]][:2]
        stats.update(projects=1,queries=n,multi=multi)
    for dest,arm,ref in [('lattice','joint',control),('sets','sets',json.loads(Path('sets/screen.json').read_bytes()))]:
        if any(stats[k]!=ref['held'][k] for k in ('queries','multi','native_all10','native_multi10')):
            raise ValueError('reference drift')
        for k in ('all10','multi10'):
            stats[dest+'_'+k] = ref['held'][arm+'_'+k]
    report.update(held=stats,passed=passed(stats))
    args.out.write_text(json.dumps(report,indent=2,allow_nan=False)+'\n')


if __name__=='__main__':
    main()
