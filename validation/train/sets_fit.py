"""Likelihood and decisions for complete sets on existing Lattice training captures."""
import argparse
from collections import Counter
from hashlib import sha256
import json
from pathlib import Path

import numpy as np
import torch
from torch import nn
from torch.nn import functional as F

from lattice_fit import Ranker, loss, read, cf
from sets_select import choose

MODES, MAX_FILES = 4, 8


def distribution(raw, mixture, valid):
    # Padding is never a potential set member. Each mode can use a different
    # scale factor since it cancels in a conditional of fixed cardinality.
    a = raw.double().clamp(-25.,25.)
    peak = a.masked_fill(~valid[:,None,:],-25.).amax(-1,keepdim=True)
    log_w = a-peak
    w = log_w.exp()*valid[:,None,:]
    bad = torch.arange(1,1+MAX_FILES,device=valid.device)>valid.sum(1,keepdim=True)
    mask = F.pad(bad.repeat(1,MODES),(0,1))
    probs = mixture.double().masked_fill(mask,-torch.inf).log_softmax(1)
    return log_w,w,probs[:,:-1].reshape(-1,MODES,MAX_FILES),probs[:,-1]


def symmetric(w):
    # Choose the last factor and combine it with products from a strict prefix.
    # No subtraction; even exp(-50 * 8) is well within float64 range.
    prefix = torch.ones_like(w)
    totals = []
    for _ in range(MAX_FILES):
        sums = (prefix*w).cumsum(-1)
        totals.append(sums[:,:,-1])
        prefix = F.pad(sums[:,:,:-1],(1,0))
    return torch.stack(totals,2)


def likelihood(dist, labels, size):
    log_w,w,log_p,log_out = dist
    k = (size.long()-1)[:,None,None].expand(-1,MODES,1)
    z = symmetric(w).gather(2,k).squeeze(-1)
    # If k exceeds slate length, only outside mass is relevant. Avoid
    # log(0) or differentiating logsumexp(-inf, ... , -inf) on that path.
    inside = labels.sum(1)==size
    joint = log_p.gather(2,k).squeeze(-1).masked_fill(~inside[:,None],0.)
    joint = joint + (log_w*labels[:,None,:]).sum(2) - z.masked_fill(~inside[:,None],1.).log()
    return torch.where(inside,joint.logsumexp(1),log_out)


class Sets(Ranker):
    def __init__(self):
        super().__init__('joint')
        self.file = nn.Sequential(nn.Linear(96,32),nn.ReLU(),nn.Dropout(.1),nn.Linear(32,MODES))
        self.mixture = nn.Sequential(nn.Linear(192,32),nn.ReLU(),nn.Dropout(.1),
                                     nn.Linear(32,MODES*MAX_FILES+1))

    def forward(self,x,m,z,v):
        h = self.encode(x,m,z,v)*v.unsqueeze(2)
        pooled = torch.cat([h.amax(1),h.sum(1)/v.sum(1,keepdim=True).clamp(min=1)],1)
        dist = distribution(self.file(h).transpose(1,2),self.mixture(pooled),v)
        aux = self.score(h).squeeze(-1).masked_fill(~v,-10000.)
        return dist,aux


def fit(data):
    x,m,_,valid,_ = data
    torch.manual_seed(3840)
    model = Sets()
    model.normalize(x,m,valid)
    opt = torch.optim.AdamW(model.parameters(),lr=.002)
    gen = torch.Generator().manual_seed(3840)
    for epoch in range(10):
        for ix in torch.randperm(len(x),generator=gen).split(32):
            a,b,c,v,y = (d[ix] for d in data)
            opt.zero_grad(set_to_none=True)
            dist,aux = model(a,b,c,v)
            value = .5*loss(aux,y[:,:-1],v)-likelihood(dist,y[:,:-1],y[:,-1]).mean()
            if not torch.isfinite(value):
                raise ValueError('loss not finite')
            value.backward()
            opt.step()
        print('sets',epoch+1,flush=True)
    return model.eval()


@torch.inference_mode()
def screen(data,model):
    stats = Counter(nonempty=len(data[0]),multi_nonempty=int((data[-1][:,-1]>1).sum()))
    for x,m,z,v,y in zip(*(d.split(32) for d in data),strict=True):
        (_,w,p,_),_ = model(x,m,z,v)
        if not (torch.isfinite(w).all() and torch.isfinite(p.exp()).all()):
            raise ValueError('invalid predictions')
        for weights,masses,n,gold in zip(w.numpy(),p.exp().numpy(),v.sum(1).tolist(),y.numpy(),strict=True):
            selected,marginal = choose(weights[:,:n],masses)
            if set(selected)!=set(marginal):
                stats['different'] += 1
            success = {k:int(gold[idx].sum()==gold[-1]) for k,idx in
                       [('sets',selected),('marginal',marginal),('native',list(range(min(10,n))))]}
            for k,ok in success.items():
                stats[k+'_all10'] += ok
                stats[k+'_multi10'] += ok*int(gold[-1]>1)
                stats[k+'_wins'] += int(success['sets']>ok)
                stats[k+'_losses'] += int(success['sets']<ok)
    for k in ['native','marginal']:
        stats[k+'_better'] = int(stats[k+'_wins']>stats[k+'_losses'])
        stats[k+'_worse'] = int(stats[k+'_wins']<stats[k+'_losses'])
    return stats


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('action',choices=['screen','freeze'])
    parser.add_argument('root',type=Path)
    parser.add_argument('--out',type=Path,required=True)
    args = parser.parse_args()
    cf.src.check()
    torch.set_num_threads(4)
    torch.use_deterministic_algorithms(True)
    old = json.loads(Path('lattice/screen.json').read_bytes())
    indices = range(len(cf.PINS))
    held = old['held_indices'] if args.action=='screen' else []
    learn = [i for i in indices if i not in held]
    report = {'fit_indices':learn,'held_indices':held,'digests':{
        str(i):sha256((args.root/f'{i}.data').read_bytes()).hexdigest() for i in indices}}
    if report['digests']!=old['digests']:
        raise ValueError('Lattice inputs changed')
    data = read(args.root,learn)
    report['training'] = {'enrolled':sum(cf.EXPECTED[cf.PINS[i][0]][0] for i in learn),
                          'nonempty':len(data[0]),'files':int(data[3].sum())}
    model = fit(data)
    if held:
        stats = Counter()
        for i in held:
            stats.update(screen(read(args.root,[i]),model))
            n,multi = cf.EXPECTED[cf.PINS[i][0]][:2]
            stats.update(projects=1,queries=n,multi=multi)
        report['held'] = stats
    else:
        np.savez(args.out/'sets.npz',**{p:t.numpy() for p,t in model.state_dict().items()})
    (args.out/(args.action+'.json')).write_text(json.dumps(report,indent=2,allow_nan=False)+'\n')


if __name__=='__main__':
    main()
