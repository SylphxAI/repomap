"""CPU interaction screen on opening reports. No inference-time access to labels."""
import argparse
from collections import Counter
from hashlib import sha256
import json
from pathlib import Path

import numpy as np
import torch
from torch import nn
from torch.nn import functional as F

from tissue import NX,ND,WORDS,SLOTS
from tissue_data import EXPECTED,src


class Ranker(nn.Module):
    def __init__(self,terms=True):
        super().__init__()
        self.terms = terms
        if terms:
            self.project = nn.Sequential(nn.Linear(NX-1,16),nn.ReLU())
            self.compare = nn.Sequential(nn.Linear(48,16),nn.ReLU())
        self.score = nn.Sequential(nn.Linear(ND+32*terms,32),nn.ReLU(),nn.Linear(32,1))

    def forward(self,x,m):
        valid = x[:,:,0:1].bool()
        if self.terms:
            present = (m[:,:,:,11]>0)&(m[:,:,:,-1]>0)&valid
            z = self.project(m[:,:,:,:-1].float()/255.) * present.unsqueeze(-1)
            peak = z.amax(1,keepdim=True)
            mean = z.sum(1,keepdim=True)/valid.sum(1,keepdim=True).unsqueeze(-1).clamp(min=1)
            u = torch.cat([z,peak.expand_as(z)-z,z-mean],3)
            h = self.compare(u)*present.unsqueeze(-1)
            x = torch.cat([x,h.amax(2),h.sum(2)],2)
        return self.score(x).squeeze(-1).masked_fill(~valid.squeeze(-1),-10000.)


def objective(logits,y,valid):
    # One softmax race per relevant file; do not make true companions compete.
    positive = y.bool() & valid
    negative = ~positive & valid
    denom = torch.logsumexp(logits.masked_fill(~negative,-10000.),1,keepdim=True)
    race = (F.softplus(denom-logits)*positive).sum(1)/positive.sum(1).clamp(min=1)
    binary = F.binary_cross_entropy_with_logits(logits,y.float(),reduction='none')
    binary = (binary*valid*(1+4*positive)).sum(1)/valid.sum(1).clamp(min=1)
    return (race+binary).mean()


def read(root,indices):
    n = sum(EXPECTED[src.PINS[i][0]][0] for i in indices)
    x = np.empty((n,SLOTS,ND),np.float32)
    m = np.empty((n,SLOTS,WORDS,NX),np.uint8)
    y = np.empty((n,SLOTS+1),np.uint8)
    j = 0
    for i in indices:
        start = j
        with (root/f'{i}.data').open('rb') as f:
            while f.peek(1):
                for a in (x,m,y):
                    row = np.load(f,allow_pickle=False)
                    if row.shape!=a.shape[1:] or row.dtype!=a.dtype:
                        raise ValueError('bad feature schema')
                    a[j] = row
                j += 1
        expected,multi = EXPECTED[src.PINS[i][0]][:2]
        if j-start!=expected or (y[start:j,-1]>1).sum()!=multi:
            raise ValueError('training counts differ')
    if not (np.isfinite(x).all() and (y[:,:-1]<=x[:,:,0]).all() and (y[:,-1]>=1).all()
            and (y[:,:-1].sum(1)<=y[:,-1]).all()):
        raise ValueError('invalid training slate')
    return tuple(map(torch.from_numpy,(x,m,y)))


def fit(data,terms):
    torch.manual_seed(3840)
    x,m,y = data
    model = Ranker(terms)
    opt = torch.optim.AdamW(model.parameters(),lr=.004)
    gen = torch.Generator().manual_seed(3840)
    for epoch in range(12):
        for ix in torch.randperm(len(x),generator=gen).split(32):
            opt.zero_grad(set_to_none=True)
            loss = objective(model(x[ix],m[ix]),y[ix,:-1],x[ix,:,0].bool())
            if not torch.isfinite(loss):
                raise ValueError('training diverged')
            loss.backward()
            opt.step()
        print('epoch',terms,epoch+1,flush=True)
    return model.eval()


def report(data):
    x,_,y = data
    return dict(queries=len(y),multi=int((y[:,-1]>1).sum()),labels=int(y[:,-1].sum()),
                files=int(x[:,:,0].sum()),in_slate=int(y[:,:-1].sum()),
                all_in_slate=int((y[:,:-1].sum(1)==y[:,-1]).sum()))


@torch.inference_mode()
def screen(data,models):
    stats = Counter(report(data))
    for x,m,y in zip(*(t.split(32) for t in data),strict=True):
        valid = x[:,:,0].bool()
        score = {'lexical':x[:,:,5], 'skip_tests':x[:,:,5].masked_fill(x[:,:,1].bool(),-10000.)}
        score.update((k,model(x,m)) for k,model in models.items())
        all10 = {}
        for k,v in score.items():
            order = v.masked_fill(~valid,-10000.).argsort(dim=1,descending=True,stable=True)[:,:10]
            use = valid if k!='skip_tests' else valid&~x[:,:,1].bool()
            ok = (y[:,:-1]*use).gather(1,order).sum(1)==y[:,-1]
            all10[k] = ok
            stats[k+'_all10'] += int(ok.sum())
            stats[k+'_multi10'] += int((ok&(y[:,-1]>1)).sum())
        for k,v in all10.items():
            stats[k+'_wins'] += int((all10['terms']&~v).sum())
            stats[k+'_losses'] += int((v&~all10['terms']).sum())
    return stats


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('action',choices=['screen','freeze'])
    parser.add_argument('root',type=Path)
    parser.add_argument('--out',type=Path,required=True)
    args = parser.parse_args()
    src.check()
    torch.set_num_threads(4)
    torch.use_deterministic_algorithms(True)
    indices = range(len(src.PINS))
    held = [i for i in indices if i%4==1] if args.action=='screen' else []
    learn = [i for i in indices if i not in held]
    result = {'fit_indices':learn,'held_indices':held,'digests':{
        str(i):sha256((args.root/f'{i}.data').read_bytes()).hexdigest() for i in indices}}
    data = read(args.root,learn)
    result['training'] = report(data)
    models = {k:fit(data,k=='terms') for k in ('file','terms')}
    if held:
        result['held'] = screen(read(args.root,held),models)
    else:
        for k,model in models.items():
            np.savez(args.out/(k+'.npz'),**{p:t.numpy() for p,t in model.state_dict().items()})
    (args.out/(args.action+'.json')).write_text(json.dumps(result,indent=2,allow_nan=False)+'\n')


if __name__=='__main__':
    main()
