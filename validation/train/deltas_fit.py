"""One fixed training screen. No path, token, project or language as a feature."""
import argparse
from collections import Counter
from hashlib import sha256
import json
from pathlib import Path

import lightgbm as lgb
import numpy as np
import currents_fit as cf


def read(root,i):
    with (root/f'{i}.data').open('rb') as f:
        while f.peek(1):
            x,z,y = (np.load(f,allow_pickle=False) for _ in range(3))
            n = len(x)
            if (not 0<n<=100 or x.shape!=(n,178) or z.shape!=(n,52)
                    or not np.isfinite(x).all() or not np.isfinite(z).all()
                    or y.shape!=(n+3,) or not np.isin(y[:-3],[0,1]).all()
                    or not 1<=y[-3]<=8 or not 0<=y[-1]<=y[-2]<=10 or sum(y[:-3])+y[-1]>y[-3]):
                raise ValueError('bad input')
            yield x,z,y[:-3],*map(int,y[-3:])


def audit(root,reference,indices):
    checks = json.loads((cf.ROOT/'currents/screen.json').read_bytes())['digests']
    for i in indices:
        raw = reference/f'{i}.data'
        if sha256(raw.read_bytes()).hexdigest()!=checks[str(i)]:
            raise ValueError('reference drift')
        for (x,_,y,total,_,_),(a,_,b,count) in zip(read(root,i),cf.read(reference,i,False),strict=True):
            if total!=count or not np.array_equal(a,x) or not np.array_equal(b,y):
                raise ValueError(f'native drift on {i}')


def fit(root,indices):
    xs,ys = [],[]
    stats = Counter()
    for i in indices:
        stats['queries'] += cf.EXPECTED[cf.PINS[i][0]][0]
        for x,z,y,total,k,h in read(root,i):
            stats.update(nonempty=1,paths=len(x),positives=int(sum(y)),labels=total)
            xs.append(np.column_stack([x,z]))
            ys.append(y)
    x,y = np.concatenate(xs),np.concatenate(ys)
    models = {}
    for key,width in [('subjects',178),('deltas',230)]:
        models[key] = lgb.train(dict(objective='binary',verbosity=-1,num_leaves=15,
                                     learning_rate=.04,min_data_in_leaf=35,lambda_l2=2.,
                                     seed=3840,deterministic=True,force_col_wise=True,num_threads=4),
                                lgb.Dataset(np.ascontiguousarray(x[:,:width]),label=y),num_boost_round=240)
    return models,stats


def select(scores):
    if not np.isfinite(scores).all():
        raise ValueError('invalid prediction')
    return list(range(min(2,len(scores))))+list(2+np.argsort(-scores[2:],kind='stable')[:8])


def score(rows,models):
    c = Counter()
    for x,z,y,total,k,h in rows:
        hits = int(y.sum())
        c.update(nonempty=1,multi_nonempty=int(total>1),pool_all=int(hits==total),
                 outside_slots=k,outside_hits=h,pool_missing=total-hits,
                 pool_extended=int(hits+h==total),pool_multi_extended=int(hits+h==total and total>1),
                 pool_multi=int(hits==total and total>1))
        arms = {'native':np.arange(min(10,len(x)))}
        mat = np.column_stack([x,z])
        for key,m in models.items():
            arms[key] = select(m.predict(mat[:,:m.num_feature()],raw_score=True,num_threads=1))
        complete = {arm:int(y[ix].sum()==total) for arm,ix in arms.items()}
        for key,hit in complete.items():
            c[key+'_all10'] += hit
            c[key+'_multi10'] += hit*(total>1)
            if key!='deltas':
                c[key+'_wins'] += complete['deltas']>hit
                c[key+'_losses'] += complete['deltas']<hit
    return c


def screen(root,models,indices):
    stats = Counter()
    for i in indices:
        c = score(read(root,i),models)
        n,multi = cf.EXPECTED[cf.PINS[i][0]][:2]
        if c['nonempty']>n or c['multi_nonempty']>multi:
            raise ValueError('sample drift')
        c.update(queries=n,multi=multi,projects=1)
        stats.update(c)
        for k in ('native','subjects'):
            stats[k+'_better'] += c[k+'_wins']>c[k+'_losses']
            stats[k+'_worse'] += c[k+'_wins']<c[k+'_losses']
    return stats


def gate(s):
    if (s['queries'],s['multi'],s['native_all10'],s['native_multi10'])!=(1922,661,1108,191):
        raise ValueError('split or outcome drift')
    return (20*(s['deltas_all10']-s['native_all10'])>=s['queries']
            and s['native_better']>s['native_worse']
            and s['deltas_all10']>max(1196,s['subjects_all10'])
            and s['deltas_multi10']>max(225,s['subjects_multi10']))


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('root',type=Path)
    p.add_argument('reference',type=Path)
    p.add_argument('out',type=Path)
    args = p.parse_args()
    cf.src.check()
    indices = range(len(cf.PINS))
    audit(args.root,args.reference,indices)
    held = [i for i in indices if i%4==1]
    learn = [i for i in indices if i not in held]
    result = {'fit_indices':learn,'held_indices':held,'digests':{
        str(i):sha256((args.root/f'{i}.data').read_bytes()).hexdigest() for i in indices}}
    models,result['training'] = fit(args.root,learn)
    result['held'] = screen(args.root,models,held)
    result['pass'] = gate(result['held'])
    with args.out.open('x') as out:
        print(json.dumps(result,indent=2,allow_nan=False),file=out)


if __name__=='__main__':
    main()
