"""Development only. Joint edit-span density from local and dilated line context."""
from collections import defaultdict

import numpy as np
import torch
from torch import nn

from budget import frontier, length
import regions


# Widths 1..16 and an overflow bin. The last two channels are auxiliary
# heads for end location and edited-line mass (not independent span scores).
MAX = 16


class Ribbon(nn.Module):
    def __init__(self):
        super().__init__()
        self.input = nn.Linear(41,32)
        self.blocks = nn.ModuleList(nn.Sequential(
            nn.Conv1d(32,32,3,dilation=d,padding=d),
            nn.GELU(), nn.Dropout(.12), nn.Conv1d(32,32,1),
        ) for d in (1,2,4,8,16))
        self.output = nn.Sequential(nn.LayerNorm(32),nn.Linear(32,MAX+3))

    def forward(self,x,n):
        i = torch.arange(x.size(1))
        keep = (i < n[:,None])[:,None,:]
        state = self.input(x).transpose(1,2) * keep
        for layer in self.blocks:
            state = (state + layer(state)) * keep
        # All true starts compete with one another across every legal width.
        z = self.output(state.transpose(1,2))
        offsets = torch.arange(MAX+3).remainder(MAX+1)
        offsets[-1] = 0
        legal = (i[:,None] + offsets) < n[:,None,None]
        return z.masked_fill(~legal,-1e9)


def targets(n, labels):
    y = torch.zeros(n,MAX+3)
    for a,b in labels:
        if not 1<=a<=b<=n:
            raise ValueError('bad interval')
        y[a-1,min(MAX,b-a)] += 1.
        y[b-1,-2] += 1.
        y[a-1:b,-1] += 1./(b-a+1)
    return y / len(labels)


def loss(z,y):
    def ce(pred,truth):
        return -(pred.flatten(1).log_softmax(1)*truth.flatten(1)).sum(1).mean()
    return ce(z[:,:,:-2],y[:,:,:-2]) + .5*ce(z[:,:,-2],y[:,:,-2]) + .5*ce(z[:,:,-1],y[:,:,-1])


def inputs(packed):
    for path,a,b,encoded in packed:
        x = regions._matrix(a,b,encoded)
        if a!=1 or x.shape!=(b,41):
            raise ValueError('bad shape')
        yield path, torch.from_numpy(x.astype('f'))


def fit(rows, epochs=9):
    groups = defaultdict(list)
    for row in rows:
        for p,x in inputs(row['features']):
            labels = row['gold'].get(p)
            if labels:
                groups[(len(x)-1).bit_length()].append((x,targets(len(x),labels)))
    torch.manual_seed(4379)
    model = Ribbon()
    opt = torch.optim.AdamW(model.parameters(),lr=.002,weight_decay=.03)
    pad = nn.utils.rnn.pad_sequence
    rng = np.random.default_rng(952)
    curve = []
    for epoch in range(epochs):
        batches = []
        for data in groups.values():
            rng.shuffle(data)
            batches.extend(data[i:i+16] for i in range(0,len(data),16))
        rng.shuffle(batches)
        if epoch==epochs*2//3:
            opt.param_groups[0]['lr'] *= .25
        total = count = 0
        for batch in batches:
            x,y = zip(*batch)
            opt.zero_grad()
            z = model(pad(x,batch_first=True),torch.tensor(list(map(len,x))))
            error = loss(z,pad(y,batch_first=True))
            error.backward()
            nn.utils.clip_grad_norm_(model.parameters(),2.,error_if_nonfinite=True)
            opt.step()
            count += len(x)
            total += error.item()*len(x)
        curve.append(total/count)
    return model.eval(),dict(paths=count,curve=curve)


def offers(p,original,pool):
    # p is normalized joint P(start,width). Overflow contributes to overlap
    # up to line 17 but never receives exact credit in the planner.
    regions = set(original)
    for h in pool:
        regions.add((h['start'], h['end']))
        if h.get('owner'):
            regions.add(tuple(h['owner']))
    scope = sorted((a,b) for a,b in regions if 1<=a<b<=len(p))
    k = len(original)
    finite = p[:,:MAX].ravel()
    points = [(int(i//MAX)+1,int(i//MAX+i%MAX)+1)
              for i in np.argsort(-finite,kind='stable')[:k] if finite[i]>0]
    starts = np.repeat(np.arange(1,len(p)+1),MAX+1)
    ends = starts + np.tile(np.arange(MAX+1),len(p))
    # Query the mass intersecting a union by removing the intervals wholly
    # contained in each gap. Width is bounded, so only 16 boundary rows
    # ever have to be inspected per gap.
    prefix = np.cumsum(np.r_[0.,p.sum(axis=1)])
    def gap(a,b):
        if a>b:
            return 0.
        m = max(a-1,b-MAX)
        sl = slice(m*(MAX+1),b*(MAX+1))
        return prefix[m]-prefix[a-1]+p.ravel()[sl][ends[sl]<=b].sum()
    def bid(plan):
        cost = length(plan)
        exact = 0.
        missed = 0.
        left = 1
        for a,b in sorted(set(plan)):
            if b-a < MAX:
                exact += p[a-1,b-a]
            missed += gap(left,a-1)
            left = max(left,b+1)
        missed += gap(left,len(p))
        score = max(0.,1.-missed)/(1+cost/480) + 6*exact
        return cost,score,plan
    options = [bid(original)]
    if len(points)==k:
        options.append(bid(points))
        for h in scope:
            options.append(bid([h]+[x for x in points if x!=h][:k-1]))
    return options


@torch.inference_mode()
def predict(model,packed,raw,pool):
    groups = defaultdict(list)
    candidates = defaultdict(list)
    for h in raw:
        groups[h['path']].append((h['start'],h['end']))
    for h in pool:
        candidates[h['path']].append(h)
    menus = {k:[(length(g),0.,g)] for k,g in groups.items()}
    for path,x in inputs(packed):
        z = model(x[None],torch.tensor([len(x)]))[0,:,:-2]
        p = z.double().flatten().softmax(0).view_as(z).numpy()
        menus[path] = offers(p,groups[path],candidates[path])
    cap = sum(map(length,groups.values()))
    plan = frontier(menus.values(),cap)
    if sum(map(length,plan))>cap or list(map(len,plan))!=list(map(len,groups.values())):
        raise ValueError('read budget exceeded')
    by_path = dict(zip(groups,map(iter,plan),strict=True))
    out = []
    for h in raw:
        a,b = next(by_path[h['path']])
        out.append(dict(path=h['path'],start=a,end=b))
    return out
