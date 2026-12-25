"""Compare a recruit-enabled and restricted readout of the same predictions."""
import argparse
from collections import Counter
from hashlib import sha256
import json
from pathlib import Path
import numpy as np
import torch
from torch import nn

from perturb_fit import Model as Parent, VIEWS, WIDTH, lf
from union_data import SLOTS


class Model(Parent):
    def __init__(self):
        super().__init__(False)
        self.base = lf.Ranker('joint',32)
        self.alt = nn.Sequential(nn.Linear(53,16),nn.ReLU())
        self.register_buffer('mean',torch.zeros(53))
        self.register_buffer('std',torch.ones(53))

    def normalize(self,x,m,v,a):
        self.base.normalize(x,m,v)
        sd,mu = torch.std_mean(lf.scale(a[v]),0,correction=0)
        self.mean.copy_(mu)
        self.std.copy_(sd.clamp(min=.001))

    def forward(self,x,m,z,v,p,a):
        h = self.alt(((lf.scale(a)-self.mean)/self.std).clamp(-4,4))
        return self.base(x,m,z,v,torch.cat([self.summarize(p),h],2))


def allocate(n):
    dims = n,SLOTS
    return (np.zeros((*dims,lf.NODE),np.float32),np.zeros((*dims,lf.LEADS,lf.EDGE),np.float32),
            np.zeros((*dims,lf.WORDS,lf.DM),np.uint8),np.zeros(dims,bool),
            np.zeros((n,SLOTS+1),np.uint8),np.zeros((*dims,VIEWS,WIDTH),np.float32),
            np.zeros((*dims,53),np.float32))


def load(args,indices):
    data = allocate(sum(lf.cf.EXPECTED[lf.cf.PINS[i][0]][0] for i in indices))
    x,m,z,v,y,p,a = data
    j = 0
    for i in indices:
        with (args.root/f'{i}.data').open('rb') as f:
            while f.peek(1):
                b,c,d,e,g,l = (np.load(f,allow_pickle=False) for _ in range(6))
                n = len(b)
                base = (b[:,0]!=100).sum()
                if (not 0<base<=100 or n>base+32 or not np.array_equal(b[:base,0],np.arange(base))
                        or len(l)!=n+1 or l[:-1].sum()>l[-1] or not 1<=l[-1]<=8
                        or not all(np.isfinite(arr).all() for arr in (b,c,d,e,g))):
                    raise ValueError('bad input')
                x[j,:n],m[j,:n,:min(lf.LEADS,n)],z[j,:n] = b,c,d
                v[j,:n] = True
                y[j,:n],y[j,-1],p[j,:n],a[j,:n] = l[:-1],l[-1],e,g
                j += 1
    return tuple(torch.from_numpy(t[:j]) for t in data)


def fit(data):
    torch.manual_seed(3840)
    model = Model()
    model.normalize(data[0],data[1],data[3],data[6])
    opt = torch.optim.AdamW(model.parameters(),lr=.002)
    gen = torch.Generator().manual_seed(3840)
    for epoch in range(10):
        for ix in torch.randperm(len(data[0]),generator=gen).split(32):
            x,m,z,v,y,p,a = (t[ix] for t in data)
            opt.zero_grad(set_to_none=True)
            value = lf.loss(model(x,m,z,v,p,a),y[:,:-1],v)
            if not torch.isfinite(value):
                raise ValueError('loss')
            value.backward()
            opt.step()
        print(epoch+1,flush=True)
    return model.eval()


def readout(scores,v,base):
    full = lf.order(scores,v)
    restricted = lf.order(scores,base)
    keep = torch.arange(10)[None,:]<base.sum(1,keepdim=True)
    return full,restricted,keep


@torch.inference_mode()
def screen(data,model):
    c = Counter(nonempty=len(data[0]))
    for x,m,z,v,y,p,a in zip(*(d.split(32) for d in data),strict=True):
        base = v & (x[...,0]<100)
        full,restricted,keep = readout(model(x,m,z,v,p,a),v,base)
        c['outside_selected'] += int((~base.gather(1,full) & keep).sum())
        target = y[:,-1]
        gold = y[:,:-1]
        c['native_pool'] += int(((gold*base).sum(1)==target).sum())
        c['union_pool'] += int((gold.sum(1)==target).sum())
        success = {'native':(gold[:,:10]*keep).sum(1)==target,
                   'restricted':(gold.gather(1,restricted)*keep).sum(1)==target,
                   'union':(gold.gather(1,full)*keep).sum(1)==target}
        for k,ok in success.items():
            c[k+'_all10'] += int(ok.sum())
            c[k+'_multi10'] += int((ok & (target>1)).sum())
            c[k+'_wins'] += int((success['union'] & ~ok).sum())
            c[k+'_losses'] += int((ok & ~success['union']).sum())
    c['better'] = int(c['native_wins']>c['native_losses'])
    c['worse'] = int(c['native_wins']<c['native_losses'])
    return c


def main():
    p = argparse.ArgumentParser(description=__doc__)
    for name in ['root','out']:
        p.add_argument(name,type=Path)
    args = p.parse_args()
    torch.set_num_threads(4)
    torch.use_deterministic_algorithms(True)
    ref = json.loads(Path('lattice/screen.json').read_bytes())
    train,held = ref['fit_indices'],ref['held_indices']
    result = dict(fit_indices=train,held_indices=held,digests={})
    for i in train+held:
        result['digests'][str(i)] = sha256((args.root/f'{i}.data').read_bytes()).hexdigest()
    model = fit(load(args,train))
    c = Counter()
    for i in held:
        c.update(screen(load(args,[i]),model))
        n,multi = lf.cf.EXPECTED[lf.cf.PINS[i][0]][:2]
        c.update(projects=1,queries=n,multi=multi)
    if c['native_all10']!=1108 or c['native_multi10']!=191:
        raise ValueError('bad baseline')
    result['held'] = c
    args.out.write_text(json.dumps(result,indent=2,allow_nan=False)+'\n')


if __name__=='__main__':
    main()
