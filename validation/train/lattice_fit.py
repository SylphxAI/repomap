"""One joint native-slate model. Offline study; not a search runtime."""
import argparse
from collections import Counter
from hashlib import sha256
import json
from pathlib import Path

import numpy as np
import torch
from torch import nn
from torch.nn import functional as F

from currents import LEADS
from lattice_data import DM, WORDS, NX, cf
from tissue_fit import objective

SLOTS = 100
NODE = 178
EDGE = 13
ARMS = ('joint','no_terms','no_graph')


def neighbors(mask):
    n = mask.shape[1]
    k = min(n,LEADS)
    different = ~torch.eye(n,k,dtype=torch.bool,device=mask.device)
    return mask[:,:,None] & mask[:,None,:k] & different


def scale(v):
    return v.sign()*v.abs().log1p()


class Ranker(nn.Module):
    def __init__(self,arm,extra=0):
        super().__init__()
        if arm not in ARMS:
            raise ValueError(arm)
        self.graph = arm!='no_graph'
        self.terms = arm!='no_terms'
        width = NODE if self.graph else 107
        self.register_buffer('center',torch.zeros(width))
        self.register_buffer('std',torch.ones(width))
        if self.terms:
            self.project = nn.Sequential(nn.Linear(DM if self.graph else NX,16),nn.ReLU())
            self.compare = nn.Sequential(nn.Linear(48,16),nn.ReLU())
        self.node = nn.Sequential(nn.Linear(width+32*self.terms+extra,48),nn.ReLU(),nn.Dropout(.15))
        if self.graph:
            self.register_buffer('edge_center',torch.zeros(EDGE))
            self.register_buffer('edge_std',torch.ones(EDGE))
            self.message = nn.Sequential(nn.Linear(96+EDGE,24),nn.ReLU())
            self.attend = nn.Linear(24,1)
        self.score = nn.Sequential(nn.Linear(48+48*self.graph,32),nn.ReLU(),nn.Dropout(.1),nn.Linear(32,1))

    def inputs(self,x):
        return x if self.graph else torch.cat([x[...,:54],x[...,70:123]],-1)

    @torch.no_grad()
    def normalize(self,x,m,valid):
        s,u = torch.std_mean(scale(self.inputs(x[valid])),0,correction=0)
        self.center.copy_(u)
        self.std.copy_(s.clamp(min=.001))
        if self.graph:
            s,u = torch.std_mean(scale(m[neighbors(valid)]),0,correction=0)
            self.edge_center.copy_(u)
            self.edge_std.copy_(s.clamp(min=.001))

    def matches(self,z,valid):
        present = z[...,11]>0
        if self.graph:
            present = present | (z[...,NX]>0)
        else:
            z = z[...,:NX]
        ok = (present & valid.unsqueeze(-1)).unsqueeze(-1)
        state = self.project(z.float()/255.) * ok
        peak = state.amax(1,keepdim=True)
        mean = state.sum(1,keepdim=True)/valid.sum(1).clamp(min=1)[:,None,None,None]
        compared = self.compare(torch.cat([state,peak-state,state-mean],3))*ok
        return torch.cat([compared.sum(2),compared.amax(2)],2)

    def edges(self,h,m,valid):
        k = m.shape[2]
        mask = neighbors(valid).unsqueeze(-1)
        e = ((scale(m)-self.edge_center)/self.edge_std).clamp(-4,4)
        src = h[:,None,:k,:].expand(-1,h.shape[1],-1,-1)
        dst = h[:,:,None,:].expand_as(src)
        message = self.message(torch.cat([e,src,dst],3))*mask
        weight = self.attend(message).masked_fill(~mask,-10000.).softmax(2)
        return torch.cat([message.amax(2),(weight*message).sum(2)],2)

    def encode(self,x,m,z,valid,extra=None):
        a = ((scale(self.inputs(x))-self.center)/self.std).clamp(-4,4)
        if self.terms:
            a = torch.cat([a,self.matches(z,valid)],2)
        if extra is not None:
            a = torch.cat([a,extra],2)
        h = self.node(a)
        if self.graph:
            h = torch.cat([h,self.edges(h,m,valid)],2)
        return h

    def forward(self,x,m,z,valid,extra=None):
        h = self.encode(x,m,z,valid,extra)
        return self.score(h).squeeze(-1).masked_fill(~valid,-10000.)


def loss(logits,y,valid):
    pos = y.bool() & valid
    denom = torch.logsumexp(logits.masked_fill(pos | ~valid,-10000.),1,keepdim=True)
    races = F.softplus(denom-logits).masked_fill(~pos,-10000.)
    hardest = torch.logsumexp(races,1)-pos.sum(1).clamp(min=1).log()
    return objective(logits,y,valid)+.5*(hardest*pos.any(1)).mean()


def order(scores,valid):
    if not torch.isfinite(scores).all():
        raise ValueError('invalid prediction')
    # Protect the first two in native order. No credit for padding.
    v = scores.clone()
    v[:,:2] = torch.inf
    return v.masked_fill(~valid,-torch.inf).argsort(dim=1,descending=True,stable=True)[:,:10]


def allocate(n):
    shape = n,SLOTS
    return (np.zeros((*shape,NODE),np.float32),np.zeros((*shape,LEADS,EDGE),np.float32),
            np.zeros((*shape,WORDS,DM),np.uint8),np.zeros(shape,bool),np.zeros((n,SLOTS+1),np.uint8))


def read(root,indices):
    baseline = json.loads(Path('currents/screen.json').read_bytes())['digests']
    data = allocate(sum(cf.EXPECTED[cf.PINS[i][0]][0] for i in indices))
    return decode(root,indices,data,baseline)


def decode(root,indices,data,baseline=None):
    x,m,z,valid,y = data
    j = 0
    for i in indices:
        check = sha256()
        with (root/f'{i}.data').open('rb') as f:
            while f.peek(1):
                a,b,c,d = (np.load(f,allow_pickle=False) for _ in range(4))
                for mat in (a,b,d):
                    np.save(check_writer(check),mat,allow_pickle=False)
                n = len(a)
                k = min(n,LEADS)
                if (not 0<n<=SLOTS or c.shape!=(n,WORDS,DM) or c.dtype!=np.uint8
                        or not np.isfinite(a).all() or not np.isfinite(b).all()):
                    raise ValueError('input drift')
                x[j,:n],m[j,:n,:k],z[j,:n] = a,b,c
                valid[j,:n] = True
                y[j,:n],y[j,-1] = d[:-1],d[-1]
                j += 1
        if baseline is not None and check.hexdigest()!=baseline[str(i)]:
            raise ValueError(f'native inputs differ: project {i}')
    return tuple(torch.from_numpy(d[:j]) for d in data)


class check_writer:
    def __init__(self,h):
        self.h = h

    def write(self,buf):
        self.h.update(buf)
        return len(buf)


def fit(data,arm):
    x,m,_,valid,_ = data
    torch.manual_seed(3840)
    model = Ranker(arm)
    model.normalize(x,m,valid)
    opt = torch.optim.AdamW(model.parameters(),lr=.002)
    gen = torch.Generator().manual_seed(3840)
    for epoch in range(10):
        for ix in torch.randperm(len(x),generator=gen).split(32):
            a,b,c,v,y = (d[ix] for d in data)
            opt.zero_grad(set_to_none=True)
            objective_value = loss(model(a,b,c,v),y[:,:-1],v)
            if not torch.isfinite(objective_value):
                raise ValueError('loss not finite')
            objective_value.backward()
            opt.step()
        print(arm,epoch+1,flush=True)
    return model.eval()


@torch.inference_mode()
def screen(data,models):
    c = Counter(nonempty=len(data[0]),multi_nonempty=int((data[-1][:,-1]>1).sum()))
    for x,m,z,v,y in zip(*(d.split(32) for d in data),strict=True):
        success = {'native':y[:,:10].sum(1)==y[:,-1]}
        for arm,model in models.items():
            chosen = order(model(x,m,z,v),v)
            success[arm] = (y[:,:-1]*v).gather(1,chosen).sum(1)==y[:,-1]
        for k,ok in success.items():
            c[k+'_all10'] += int(ok.sum())
            c[k+'_multi10'] += int((ok & (y[:,-1]>1)).sum())
            c[k+'_wins'] += int((success['joint'] & ~ok).sum())
            c[k+'_losses'] += int((ok & ~success['joint']).sum())
    for k in ['native',*models]:
        c[k+'_better'] = int(c[k+'_wins']>c[k+'_losses'])
        c[k+'_worse'] = int(c[k+'_wins']<c[k+'_losses'])
    return c


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('action',choices=['screen','freeze'])
    parser.add_argument('root',type=Path)
    parser.add_argument('--out',type=Path,required=True)
    args = parser.parse_args()
    cf.src.check()
    torch.set_num_threads(4)
    torch.use_deterministic_algorithms(True)
    indices = range(len(cf.PINS))
    held = [i for i in indices if i%4==1] if args.action=='screen' else []
    learn = [i for i in indices if i not in held]
    report = {'fit_indices':learn,'held_indices':held,'digests':{
        str(i):sha256((args.root/f'{i}.data').read_bytes()).hexdigest() for i in indices}}
    data = read(args.root,learn)
    report['training'] = {'enrolled':sum(cf.EXPECTED[cf.PINS[i][0]][0] for i in learn),
                          'nonempty':len(data[0]),'files':int(data[3].sum())}
    if held:
        test = [read(args.root,[i]) for i in held]
        models = {k:fit(data,k) for k in ARMS}
        stats = Counter()
        for i,block in zip(held,test,strict=True):
            stats.update(screen(block,models))
            n,multi = cf.EXPECTED[cf.PINS[i][0]][:2]
            stats.update(projects=1,queries=n,multi=multi)
        report['held'] = stats
    else:
        model = fit(data,'joint')
        np.savez(args.out/'joint.npz',**{p:t.numpy() for p,t in model.state_dict().items()})
    (args.out/(args.action+'.json')).write_text(json.dumps(report,indent=2,allow_nan=False)+'\n')


if __name__=='__main__':
    main()
