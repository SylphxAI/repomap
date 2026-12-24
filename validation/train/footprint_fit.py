"""Surviving introductions vs unmatched history on training projects only."""
import argparse
from collections import Counter
from hashlib import sha256
import json
from pathlib import Path
import numpy as np
import torch
from torch import nn

from footprint import WIDTH
import lattice_fit as lf


class Model(nn.Module):
    def __init__(self,history):
        super().__init__()
        self.history = int(history)
        self.base = lf.Ranker('joint',WIDTH)
        self.register_buffer('mean',torch.zeros(WIDTH))
        self.register_buffer('std',torch.ones(WIDTH))

    @torch.no_grad()
    def normalize(self,x,m,z,v,y,p):
        self.base.normalize(x,m,v)
        s,u = torch.std_mean(lf.scale(p[:,self.history][v]),0,correction=0)
        self.mean.copy_(u)
        self.std.copy_(s.clamp(min=.001))

    def forward(self,x,m,z,v,p):
        h = ((lf.scale(p[:,self.history])-self.mean)/self.std).clamp(-4,4)
        return self.base(x,m,z,v,h)


def load(args,indices):
    data = lf.read(args.lattice,indices)
    x,_,_,valid,_ = data
    p = torch.zeros(len(x),2,lf.SLOTS,WIDTH)
    j = 0
    for i in indices:
        with (args.root/f'{i}.data').open('rb') as f:
            while f.peek(1):
                a = np.load(f,allow_pickle=False)
                if (a.shape!=(2,int(valid[j].sum()),WIDTH) or not np.isfinite(a).all()
                        or a.dtype!=np.float32 or a.min()<0):
                    raise ValueError('capture drift')
                p[j,:,:a.shape[1]] = torch.from_numpy(a)
                j += 1
    if j!=len(x):
        raise ValueError('missing rows')
    return (*data,p)


def fit(data,history):
    torch.manual_seed(3840)
    model = Model(history)
    model.normalize(*data)
    opt = torch.optim.AdamW(model.parameters(),lr=.002)
    gen = torch.Generator().manual_seed(3840)
    for epoch in range(10):
        for ix in torch.randperm(len(data[0]),generator=gen).split(32):
            x,m,z,v,y,p = (a[ix] for a in data)
            opt.zero_grad(set_to_none=True)
            value = lf.loss(model(x,m,z,v,p),y[:,:-1],v)
            if not torch.isfinite(value):
                raise ValueError('loss')
            value.backward()
            opt.step()
        print(history,epoch+1,flush=True)
    return model.eval()


@torch.inference_mode()
def screen(data,models):
    c = Counter(nonempty=len(data[0]))
    for x,m,z,v,y,p in zip(*(d.split(32) for d in data),strict=True):
        success = {'native':y[:,:10].sum(1)==y[:,-1]}
        for k,model in models.items():
            s = model(x,m,z,v) if k=='lattice' else model(x,m,z,v,p)
            success[k] = (y[:,:-1]*v).gather(1,lf.order(s,v)).sum(1)==y[:,-1]
        for k,ok in success.items():
            c[k+'_all10'] += int(ok.sum())
            c[k+'_multi10'] += int((ok & (y[:,-1]>1)).sum())
            c[k+'_wins'] += int((success['full'] & ~ok).sum())
            c[k+'_losses'] += int((ok & ~success['full']).sum())
    c['better'] = int(c['native_wins']>c['native_losses'])
    c['worse'] = int(c['native_wins']<c['native_losses'])
    return c


def main():
    p = argparse.ArgumentParser(description=__doc__)
    for name in ['lattice','root','out']:
        p.add_argument(name,type=Path)
    args = p.parse_args()
    torch.set_num_threads(4)
    torch.use_deterministic_algorithms(True)
    ref = json.loads(Path('lattice/screen.json').read_bytes())
    train,held = ref['fit_indices'],ref['held_indices']
    result = dict(fit_indices=train,held_indices=held,digests={})
    for i in train+held:
        if sha256((args.lattice/f'{i}.data').read_bytes()).hexdigest()!=ref['digests'][str(i)]:
            raise ValueError('lattice drift')
        result['digests'][str(i)] = sha256((args.root/f'{i}.data').read_bytes()).hexdigest()
    data = load(args,train)
    models = dict(full=fit(data,False),history=fit(data,True),lattice=lf.fit(data[:-1],'joint'))
    c = Counter()
    for i in held:
        c.update(screen(load(args,[i]),models))
        n,multi = lf.cf.EXPECTED[lf.cf.PINS[i][0]][:2]
        c.update(projects=1,queries=n,multi=multi)
    result['held'] = c
    args.out.write_text(json.dumps(result,indent=2,allow_nan=False)+'\n')


if __name__=='__main__':
    main()
