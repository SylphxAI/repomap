"""One hierarchical path distribution over native hits vs a flat control."""
import argparse
from collections import Counter
from hashlib import sha256
import json
from pathlib import Path

import numpy as np
import torch
from torch import nn
from torch.nn import functional as F

import lattice_fit as lf
from lattice_fit import cf


def topology(parents,n):
    p = list(map(int,parents))
    if n<1 or not n<=len(p)<2*n or not all(a==-1 or n<=a<max(n,i) or (i<n and n<=a<len(p))
                                           for i,a in enumerate(p)):
        raise ValueError('invalid parent order')
    counts = Counter(p)
    if counts[-1]<min(n,2) or any(counts[i]<2 for i in range(n,len(p))):
        raise ValueError('invalid branch')
    leaves,nodes = [],[]
    for i in range(n):
        j = i
        while j!=-1:
            leaves.append(i)
            nodes.append(j)
            j = p[j]
    return (np.asarray(leaves),np.asarray(nodes),np.asarray(p)+1,np.arange(len(p))<n)


def combine(trees,width):
    offset = 0
    rows = []
    for b,(leaves,nodes,group,file) in enumerate(trees):
        rows.append((leaves+b*width,nodes+offset-b,group+offset,file))
        offset += len(group)+1
    return tuple(torch.from_numpy(np.concatenate(a)) for a in zip(*rows,strict=True))


def path_scores(score,topo,valid):
    leaves,nodes,group,file = topo
    # Parent indices include reserved root ID per sample, node IDs have no gaps.
    buffer = score.new_full((len(file)+len(valid),),-torch.inf)
    maximum = buffer.scatter_reduce_(0,group,score.detach(),'amax')[group]
    shifted = score-maximum
    den = torch.zeros_like(buffer).scatter_add_(0,group,shifted.exp())[group]
    local = shifted-den.log()
    result = score.new_zeros(valid.numel()).scatter_add_(0,leaves,local[nodes])
    return result.view(valid.shape).masked_fill(~valid,-10000.)


class Model(lf.Ranker):
    def __init__(self):
        super().__init__('joint')
        self.score = nn.Sequential(nn.Linear(194,32),nn.ReLU(),nn.Dropout(.1),nn.Linear(32,1))

    def forward(self,x,m,z,valid,trees):
        h = self.encode(x,m,z,valid)
        topo = combine(trees,x.shape[1])
        leaves,nodes,_,file = topo
        rows = h.flatten(0,1)[leaves]
        count = torch.bincount(nodes,minlength=len(file)).float().unsqueeze(1)
        dst = rows.new_zeros((len(file),rows.shape[1]))
        mean = dst.index_add(0,nodes,rows)/count
        peak = dst.scatter_reduce(0,nodes[:,None].expand_as(rows),rows,'amax',include_self=False)
        features = torch.cat([mean,peak,count.log(),file[:,None].float()],1)
        return path_scores(self.score(features).squeeze(1),topo,valid)


def objective(logp,y,v):
    pos = y.bool() & v
    count = pos.sum(1).clamp(min=1)
    nll = -(logp*pos).sum(1)/count
    denom = torch.logsumexp(logp.masked_fill(pos | ~v,-10000.),1,keepdim=True)
    races = F.softplus(denom-logp).masked_fill(~pos,-10000.)
    hardest = torch.logsumexp(races,1)-count.log()
    return (nll+.5*hardest*pos.any(1)).mean()


def read(root,slates,indices):
    data = lf.read(slates,indices)
    trees = {'descent':[],'flat':[]}
    lengths = iter(data[3].sum(1).tolist())
    for i in indices:
        with (root/f'{i}.data').open('rb') as f:
            while f.peek(1):
                n = next(lengths)
                trees['descent'].append(topology(np.load(f,allow_pickle=False),n))
                trees['flat'].append(topology([-1]*n,n))
    if next(lengths,None) is not None:
        raise ValueError('missing tree')
    return data,trees


def fit(data,trees,arm):
    torch.manual_seed(3840)
    model = Model()
    model.normalize(data[0],data[1],data[3])
    opt = torch.optim.AdamW(model.parameters(),lr=.002)
    gen = torch.Generator().manual_seed(3840)
    for epoch in range(10):
        for ix in torch.randperm(len(data[0]),generator=gen).split(32):
            x,m,z,v,y = (d[ix] for d in data)
            opt.zero_grad(set_to_none=True)
            logits = model(x,m,z,v,[trees[arm][i] for i in ix.tolist()])
            loss = objective(logits,y[:,:-1],v)
            if not torch.isfinite(loss):
                raise ValueError('invalid objective')
            loss.backward()
            opt.step()
        print(arm,epoch+1,flush=True)
    return model.eval()


@torch.inference_mode()
def screen(data,trees,models):
    c = Counter(nonempty=len(data[0]),multi_nonempty=int((data[-1][:,-1]>1).sum()))
    for i in range(0,len(data[0]),32):
        x,m,z,v,y = (d[i:i+32] for d in data)
        success = {'native':y[:,:10].sum(1)==y[:,-1]}
        for arm,model in models.items():
            logits = model(x,m,z,v,trees[arm][i:i+32])
            torch.testing.assert_close(logits.exp().sum(1),torch.ones(len(y)),atol=2e-5,rtol=0.)
            best = lf.order(logits,v)
            success[arm] = (y[:,:-1]*v).gather(1,best).sum(1)==y[:,-1]
        for k,ok in success.items():
            c[k+'_all10'] += int(ok.sum())
            c[k+'_multi10'] += int((ok & (y[:,-1]>1)).sum())
            c[k+'_wins'] += int((success['descent'] & ~ok).sum())
            c[k+'_losses'] += int((ok & ~success['descent']).sum())
    for k in ['native',*models]:
        c[k+'_better'] = int(c[k+'_wins']>c[k+'_losses'])
        c[k+'_worse'] = int(c[k+'_wins']<c[k+'_losses'])
    return c


def main():
    p = argparse.ArgumentParser(description=__doc__)
    for name in ('root','slates','out'):
        p.add_argument(name,type=Path)
    args = p.parse_args()
    cf.src.check()
    torch.set_num_threads(4)
    torch.use_deterministic_algorithms(True)
    indices = range(len(cf.PINS))
    held = [i for i in indices if i%4==1]
    learn = [i for i in indices if i not in held]
    report = {'fit_indices':learn,'held_indices':held,'digests':{
        str(i):sha256((args.root/f'{i}.data').read_bytes()).hexdigest() for i in indices}}
    base = json.loads((cf.ROOT/'lattice/screen.json').read_bytes())
    for i in indices:
        if sha256((args.slates/f'{i}.data').read_bytes()).hexdigest()!=base['digests'][str(i)]:
            raise ValueError('stale slates')
    data,trees = read(args.root,args.slates,learn)
    report['training'] = {'enrolled':sum(cf.EXPECTED[cf.PINS[i][0]][0] for i in learn),
                          'nonempty':len(data[0]),'files':int(data[3].sum())}
    models = {k:fit(data,trees,k) for k in trees}
    stats = Counter()
    for i in held:
        stats.update(screen(*read(args.root,args.slates,[i]),models))
        n,multi = cf.EXPECTED[cf.PINS[i][0]][:2]
        stats.update(projects=1,queries=n,multi=multi)
    report['held'] = stats
    with args.out.open('x') as out:
        json.dump(report,out,indent=2,allow_nan=False)
        out.write('\n')


if __name__=='__main__':
    main()
