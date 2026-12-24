"""Joint training on file retrieval and local edit responsibility (offline only)."""
import argparse
from collections import Counter
from hashlib import sha256
import json
from pathlib import Path

import numpy as np
import torch
from torch import nn

from atlas_data import BANDS,CHANNELS,SHAPE
import lattice_fit as lf


class Atlas(nn.Module):
    def __init__(self):
        super().__init__()
        self.register_buffer('bits',1<<torch.arange(lf.WORDS,dtype=torch.int32))
        self.word = nn.Sequential(nn.Linear(lf.NX,CHANNELS*8),nn.ReLU())
        self.local = nn.Sequential(nn.Linear(SHAPE+16,16),nn.ReLU())
        self.compare = nn.Sequential(nn.Linear(16*5,12),nn.ReLU())
        self.point = nn.Linear(12,1)
        self.ranker = lf.Ranker('joint',extra=14)

    def pool(self,z,b):
        # Four int32 postings per block. The neighborhood includes every direct hit.
        word = self.word(z[...,:lf.NX].float()/255.).view(-1,CHANNELS,8)
        a = b.flatten(0,2)
        rb,rw = ((a[:,3,None]&self.bits)!=0).nonzero(as_tuple=True)
        hits = (a[rb]&self.bits[rw,None])!=0
        emb = word[(rb//b.shape[2])*lf.WORDS+rw]
        state = (hits.unsqueeze(-1)*emb).sum(1)
        dst = state.new_zeros(len(a),8)
        peak = dst.scatter_reduce(0,rb[:,None].expand_as(state),state,'amax')
        sums = dst.index_add(0,rb,state)
        return torch.cat([sums,peak],1).view(*b.shape[:3],16)

    def locate(self,z,v,b,s):
        ok = (s[...,0]>0) & v.unsqueeze(-1)
        h = self.local(torch.cat([s.float()/255.,self.pool(z,b)],-1))*ok.unsqueeze(-1)
        peak = h.amax(2,keepdim=True)
        mean = h.sum(2,keepdim=True)/ok.sum(2,keepdim=True).unsqueeze(-1).clamp(min=1)
        top = peak.amax(1,keepdim=True)
        center = h.sum((1,2),keepdim=True)/ok.sum((1,2),keepdim=True).unsqueeze(-1).clamp(min=1)
        g = self.compare(torch.cat([h,peak-h,h-mean,top-h,h-center],-1))*ok.unsqueeze(-1)
        logits = self.point(g).squeeze(-1).masked_fill(~ok,-10000.)
        mx = logits.amax(2,keepdim=True)
        lse = torch.logsumexp(logits,2,keepdim=True)
        avg = (logits.softmax(2).unsqueeze(-1)*g).sum(2)
        out = torch.cat([mx,lse,avg],2)*ok.any(2,keepdim=True)
        return logits,out

    def forward(self,x,m,z,v,b,s):
        logits,extra = self.locate(z,v,b,s)
        return self.ranker(x,m,z,v,extra),logits


def location_loss(logits,t):
    # Average among observable reports only. A batch with no visible labels has zero weight.
    logp = logits.flatten(1).log_softmax(1)
    pos = t.flatten(1)
    n = pos.sum(1)
    return -((logp*pos).sum(1)/n.clamp(min=1)).sum()/(n>0).sum().clamp(min=1)


def read(root,blocks,indices):
    data = lf.read(root,indices)
    valid,y = data[3].numpy(),data[4].numpy()
    shape = (*valid.shape,BANDS)
    b = np.zeros((*shape,CHANNELS),np.uint32)
    s = np.zeros((*shape,SHAPE),np.uint8)
    t = np.zeros(shape,np.uint8)
    j = 0
    for i in indices:
        with (blocks/f'{i}.data').open('rb') as f:
            while f.peek(1):
                n = valid[j].sum()
                for mat in (b,s,t):
                    a = np.load(f,allow_pickle=False)
                    if mat[j,:n].shape!=a.shape or mat.dtype!=a.dtype:
                        raise ValueError('shape drift')
                    mat[j,:n] = a
                if (not np.isin(s[j,:,:,0],[0,255]).all() or t[j].max()>1
                        or np.any(t[j]>(s[j,:,:,0]!=0)) or np.any(t[j]>y[j,:-1,None])
                        or np.any(b[j,:,:,:3]&~b[j,:,:,3:])):
                    raise ValueError('invalid block')
                j += 1
    if j!=len(valid):
        raise ValueError('incomplete')
    return (*data[:4],torch.from_numpy(b.view(np.int32)),torch.from_numpy(s),data[-1],torch.from_numpy(t))


def fit(data,arm):
    torch.manual_seed(3840)
    model = Atlas()
    model.ranker.normalize(data[0],data[1],data[3])
    opt = torch.optim.AdamW(model.parameters(),lr=.002)
    gen = torch.Generator().manual_seed(3840)
    for epoch in range(10):
        for ix in torch.randperm(len(data[0]),generator=gen).split(16):
            *inputs,y,t = [d[ix] for d in data]
            opt.zero_grad(set_to_none=True)
            scores,points = model(*inputs)
            value = lf.loss(scores,y[:,:-1],inputs[3]) + (.5 if arm=='atlas' else 0)*location_loss(points,t)
            if not torch.isfinite(value):
                raise ValueError('loss not finite')
            value.backward()
            opt.step()
        print(arm,epoch+1,flush=True)
    return model.eval()


@torch.inference_mode()
def screen(data,models):
    stats = Counter(nonempty=len(data[0]))
    for *inputs,y,t in zip(*(d.split(16) for d in data),strict=True):
        v = inputs[3]
        stats['observable'] += int(t.flatten(1).any(1).sum())
        ok = {'native':y[:,:10].sum(1)==y[:,-1]}
        for arm,model in models.items():
            scores,points = model(*inputs)
            if not torch.isfinite(points).all():
                raise ValueError('nonfinite location')
            ix = lf.order(scores,v)
            ok[arm] = (y[:,:-1]*v).gather(1,ix).sum(1)==y[:,-1]
            block = points.flatten(1).argmax(1,keepdim=True)
            stats[arm+'_top1'] += int(t.flatten(1).gather(1,block).sum())
        for k,r in ok.items():
            stats[k+'_all10'] += int(r.sum())
            stats[k+'_multi10'] += int((r & (y[:,-1]>1)).sum())
            stats[k+'_wins'] += int((ok['atlas'] & ~r).sum())
            stats[k+'_losses'] += int((r & ~ok['atlas']).sum())
    for k in ('native','masked'):
        stats[k+'_better'] = int(stats[k+'_wins']>stats[k+'_losses'])
        stats[k+'_worse'] = int(stats[k+'_wins']<stats[k+'_losses'])
    return stats


def passed(c):
    return ((c['atlas_all10']-c['native_all10'])*20>=c['queries']
            and c['native_better']>c['native_worse'] and c['atlas_top1']>c['masked_top1']
            and all(c['atlas_'+k]>max(c[a+'_'+k] for a in ('native','masked','lattice','sets'))
                    for k in ('all10','multi10')))


def main():
    p = argparse.ArgumentParser(description=__doc__)
    for name in ['root','blocks','out']:
        p.add_argument(name,type=Path)
    args = p.parse_args()
    lf.cf.src.check()
    torch.set_num_threads(4)
    torch.use_deterministic_algorithms(True)
    control = json.loads(Path('lattice/screen.json').read_bytes())
    learn,held = (control[k+'_indices'] for k in ('fit','held'))
    if learn!=[i for i in range(len(lf.cf.PINS)) if i%4!=1] or held!=list(range(1,23,4)):
        raise ValueError('split drift')
    for i in learn+held:
        if sha256((args.root/f'{i}.data').read_bytes()).hexdigest()!=control['digests'][str(i)]:
            raise ValueError('slate drift')
    data = read(args.root,args.blocks,learn)
    report = {'fit_indices':learn,'held_indices':held,'digests':{
        str(i):sha256((args.blocks/f'{i}.data').read_bytes()).hexdigest() for i in learn+held},
        'train_nonempty':len(data[0]),'train_observable':int(data[-1].flatten(1).any(1).sum())}
    models = {k:fit(data,k) for k in ('atlas','masked')}
    stats = Counter()
    for i in held:
        stats.update(screen(read(args.root,args.blocks,[i]),models))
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
