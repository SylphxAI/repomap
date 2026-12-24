"""Prediction stability on report interventions. No benchmark inputs."""
import argparse
from collections import Counter
from hashlib import sha256
import json
from pathlib import Path
import numpy as np
import torch
from torch import nn

from perturb_data import WIDTH, VIEWS
import lattice_fit as lf


class Model(nn.Module):
    def __init__(self,heading):
        super().__init__()
        self.heading = heading
        self.shared = nn.Sequential(nn.Linear(WIDTH,8),nn.ReLU())
        self.pair = nn.Sequential(nn.Linear(16,8),nn.ReLU())
        self.merge = nn.Sequential(nn.Linear(40,16),nn.ReLU())
        self.base = lf.Ranker('joint',16)

    def summarize(self,p):
        h = self.shared(p)*p[...,:1]
        if self.heading:
            h = torch.cat([h[:,:,:1],torch.zeros_like(h[:,:,1:])],dim=2)
        z = self.pair(h[:,:,3:].unflatten(2,(4,2)).flatten(3))
        return self.merge(torch.cat([h[:,:,:3].flatten(2),z.amax(2),z.mean(2)],dim=2))

    def forward(self,x,m,z,v,p):
        return self.base(x,m,z,v,self.summarize(p))


def load(args,indices):
    data = lf.read(args.lattice,indices)
    x,_,_,valid,_ = data
    p = torch.zeros(len(x),lf.SLOTS,VIEWS,WIDTH)
    j = 0
    for i in indices:
        with (args.root/f'{i}.data').open('rb') as f:
            while f.peek(1):
                a = np.load(f,allow_pickle=False)
                if (a.shape!=(int(valid[j].sum()),VIEWS,WIDTH) or not np.isfinite(a).all()
                        or np.abs(a).max()>1):
                    raise ValueError('capture drift')
                p[j,:len(a)] = torch.from_numpy(a)
                j += 1
    if j!=len(x):
        raise ValueError('missing rows')
    return (*data,p)


def fit(data,heading):
    torch.manual_seed(3840)
    model = Model(heading)
    model.base.normalize(data[0],data[1],data[3])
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
        print(heading,epoch+1,flush=True)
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
    models = dict(full=fit(data,False),heading=fit(data,True),lattice=lf.fit(data[:-1],'joint'))
    c = Counter()
    for i in held:
        c.update(screen(load(args,[i]),models))
        c.update(json.loads((args.root/f'{i}.json').read_bytes()))
        n,multi = lf.cf.EXPECTED[lf.cf.PINS[i][0]][:2]
        c.update(projects=1,queries=n,multi=multi)
    result['held'] = c
    args.out.write_text(json.dumps(result,indent=2,allow_nan=False)+'\n')


if __name__=='__main__':
    main()
