"""Development only. A distribution on single files and unordered pairs."""
from collections import Counter, defaultdict
import json
from pathlib import Path
import re
import sys
import traceback
from tempfile import TemporaryDirectory

import numpy as np
from scipy.optimize import minimize
from scipy.special import softmax

import native
from native import dev, learn, short, subject_dev, training, reports, panel


def unary(files):
    n = len(files)
    x = native.design(files)
    rank = np.arange(1, n+1)
    # Native order as prior. Attenuate scales that vary with query length.
    a = x[:, [0,1,3,4,5,8,9,11,12,13,15,16,17,19,20,21,23,24,25,26,27,
              28,31,32,33,34,35,36,37,38,39,40,41,42,43,44,45,46,47,49]]
    a = np.log1p(np.clip(a,0,None))
    a = (a - a.mean(axis=0)) / (a.std(axis=0)+.20)
    return np.column_stack((-np.log(rank), rank==1, a))


def path_parts(path):
    parent, _, name = path.lower().rpartition('/')
    stem, _, ext = name.rpartition('.')
    terms = set(re.findall(r'[a-z0-9]{2,}', stem))
    return parent, stem, ext, terms, parent.split('/') if parent else []


def relations(files, pairs, indices):
    n = len(files)
    link = np.zeros((n,n,4))
    ix = {k:i for i,k in enumerate(indices)}
    for i,j,group,fwd,bwd,mass in pairs:
        if i in ix and j in ix:
            link[ix[i],ix[j]] = [group,fwd,bwd,mass]
            link[ix[j],ix[i]] = [group,bwd,fwd,mass]
    path = np.zeros((n,n,6))
    parts = [path_parts(f['path']) for f in files]
    for i,(p,s,e,t,d) in enumerate(parts):
        for j,(q,u,v,w,h) in enumerate(parts[:i]):
            same = 0
            for a,b in zip(d,h):
                if a != b:
                    break
                same += 1
            path[i,j] = path[j,i] = [p==q, s==u, e==v, len(t&w)/max(1,len(t|w)),
                                      same/max(len(d),len(h),1), 1/(1+len(d)+len(h)-2*same)]
    # Link lift: connections among hubs are less informative.
    raw = np.concatenate((path, np.log1p(link), link[:,:,1:]>0),axis=2)
    denom = np.sqrt((1+raw.sum(axis=0,keepdims=True))*(1+raw.sum(axis=1,keepdims=True)))
    return np.concatenate([raw,raw/denom],axis=2)


def view(row,field):
    excluded = set(row['tests'])
    ids = [i for i,f in enumerate(row[field]) if f['path'] not in excluded]
    files = [row[field][i] for i in ids]
    return ids,files


def examples(rows):
    for row in rows:
        ids, files = view(row,'core')
        y = np.array([f['path'] in row['gold'] for f in files],float)
        if not y.any() or y.all():
            continue
        x = unary(files)
        yield 0,x,y/y.sum(),1.
        if y.sum() > 1:
            pair = relations(files,row['pairs'][1],ids)
            for i in np.flatnonzero(y):
                keep = np.arange(len(y)) != i
                yield 1,np.column_stack([x[keep],pair[i,keep]]),y[keep]/(y.sum()-1.),1./y.sum()


def logistic(data, prior):
    xs,ys,weights = zip(*data)
    x = np.concatenate(xs)
    group = np.repeat(np.arange(len(ys)), [len(y) for y in ys])
    offsets = np.cumsum([0]+[len(y) for y in ys[:-1]])
    target = np.concatenate(ys)
    base = np.zeros(x.shape[1])
    base[0] = prior
    def obj(w):
        z = x @ w
        z -= np.maximum.reduceat(z,offsets)[group]
        e = np.exp(z)
        sums = np.add.reduceat(e,offsets)[group]
        loss = np.sum(target*(np.log(sums)-z)*weight)
        grad = x.T @ ((e/sums-target)*weight)
        return loss + 12*np.sum((w-base)**2), grad + 24*(w-base)
    weight = np.asarray(weights)[group]
    fit = minimize(obj,base,method='L-BFGS-B',jac=True)
    dev.require(fit.success and np.isfinite(fit.x).all(),'fit')
    return fit.x.tolist()


def fit(rows):
    arms = [[],[]]
    for kind,*data in examples(rows):
        arms[kind].append(data)
    return dict(first=logistic(arms[0],1.25),second=logistic(arms[1],.75))


def posterior(x, pair, model):
    first = softmax(x @ model['first'])
    k = x.shape[1]
    cond = x @ model['second'][:k] + pair @ model['second'][k:]
    np.fill_diagonal(cond,-np.inf)
    directed = first[:,None]*softmax(cond,axis=1)
    return first, directed+directed.T


def select(p, joint, budget=10, multi=.35):
    # Expected mass lost by dropping i = singleton + pairs still inside.
    # Greedy backwards elimination for coverage; marginal order inside.
    one = (1-multi)*p
    incident = multi*joint
    marginal = one+incident.sum(axis=1)
    cost = marginal.copy()
    tail = []
    while len(p)-len(tail) > budget:
        i = len(p)-1-int(np.argmin(cost[::-1]))
        tail.append(i)
        cost[i] = np.inf
        cost -= incident[i]
    head = [int(i) for i in np.argsort(-marginal,kind='stable') if np.isfinite(cost[i])]
    return head+tail[::-1]


def rank(row,field,model):
    order = [f['path'] for f in row[field]]
    ids,files = view(row,field)
    if len(files) < 2:
        return order
    x = unary(files)
    pairs = relations(files,row['pairs'][int(field=='core')],ids)
    for slot,i in zip(ids,select(*posterior(x,pairs,model))):
        order[slot] = files[i]['path']
    return order


def evaluate(models,rows,counts):
    for row in rows:
        for field in ('files','core'):
            original = [f['path'] for f in row[field]]
            paths = rank(row,field,models[int(row['long'])])
            dev.require(sorted(paths)==sorted(original) and len(paths)==len(set(paths)),'permutation')
            gold = set(row['gold'])-(set(row['tests']) if field=='core' else set())
            if not gold:
                continue
            c = counts[row['group']+'_'+field][row['repo']]
            c['queries']+=1
            c['multi']+=len(gold)>1
            c['ceiling']+=gold.issubset(original)
            ok=[]
            for key,order in [('base',original),('model',paths)]:
                ok.append(gold.issubset(order[:10]))
                c[key+'_all10']+=ok[-1]
                c[key+'_multi10']+=ok[-1] and len(gold)>1
                c[key+'_top1']+=bool(order) and order[0] in gold
                c[key+'_rr_sum']+=next((1/i for i,p in enumerate(order,1) if p in gold),0.)
            c['wins']+=ok==[False,True]
            c['losses']+=ok==[True,False]


def both(rows):
    return [fit([r for r in rows if r['long']==flag]) for flag in [False,True]]


def main():
    binary = Path(sys.argv[1]).resolve(strict=True)
    out = Path(sys.argv[2])
    subject_dev.check_pins()
    with TemporaryDirectory() as tmp:
        cache = Path(tmp)
        train = native.tagged('history_oof',short.history(binary,training.samples(cache),short.TRAIN_SHA),1441)
        train += native.tagged('report_oof',native.collect(binary,reports.samples(cache)),472)
        counts = defaultdict(lambda: defaultdict(Counter))
        for tr,valid in learn.folds(train):
            evaluate(both(tr),valid,counts)
        model = both(train)
        (out/'model.json').write_text(json.dumps(model,allow_nan=False)+'\n')
        def test(rows):
            rows = list(rows)
            dev.require(not {r['repo'].lower() for r in train}&{r['repo'].lower() for r in rows},'overlap')
            evaluate(model,rows,counts)
        test(native.diagnostic(binary,cache))
        test(native.tagged('subject_dev',short.history(binary,subject_dev.samples(cache),subject_dev.EXPECTED_SHA256),514))
        test(native.tagged('python_dev',native.collect(binary,panel.samples(cache)),182))
        (out/'summary.json').write_text(json.dumps(native.summarize(counts),indent=2,allow_nan=False)+'\n')


if __name__=='__main__':
    try:
        main()
    except Exception as e:
        frame=traceback.extract_tb(e.__traceback__)[-1]
        raise SystemExit(f'{type(e).__name__} at {Path(frame.filename).name}:{frame.lineno}') from None
