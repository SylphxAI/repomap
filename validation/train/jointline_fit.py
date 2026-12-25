"""One fixed screen, aggregate counts and input digests only."""
from collections import Counter
from hashlib import file_digest
import json
from pathlib import Path
import sys

import numpy as np
import currents_fit as cf
import jointline as model
import paired


def read(f):
    row = json.loads(f.readline())
    gold = {p:spans for p,spans in row['gold']}
    groups,raw = [],[]
    for (p,a,b),n in zip(row['raw'],row['sizes'],strict=True):
        if not (1<=a<=a+n-1<=b):
            raise ValueError('invalid slot')
        groups.append([(p,i) for i in range(a-1,a-1+n)])
        raw.append(dict(path=p,start=a,end=b))
    x = np.load(f,allow_pickle=False)
    if x.shape!=(sum(map(len,groups)),model.TOTAL) or not np.isfinite(x).all():
        raise ValueError('bad input')
    return raw,groups,x,gold


def samples(root,i):
    n = multi = intervals = 0
    with (root/f'{i}.data').open('rb') as f:
        while f.peek(1):
            raw,groups,x,gold = read(f)
            n += 1
            multi += len(gold)>1
            intervals += sum(map(len,gold.values()))
            yield raw,groups,x,gold
    if [n,multi,intervals]!=cf.EXPECTED[cf.PINS[i][0]][:3]:
        raise ValueError('incomplete training project')


def labels(groups,gold):
    singles = {(p,a-1) for p,spans in gold.items() for a,b in spans if a==b}
    return np.array([key in singles for group in groups for key in group],np.uint8)


ARMS = {'joint':model.TOTAL,'static':model.LOCAL}


def fit(root,indices,counts):
    xs,ys = [],[]
    for i in indices:
        for raw,groups,x,gold in samples(root,i):
            y = labels(groups,gold)
            xs.append(x)
            ys.append(y)
            counts.update(reports=1,slots=len(groups),lines=len(x),positives=int(y.sum()),
                          positive_reports=int(y.any()))
    x = np.concatenate(xs)
    y = np.concatenate(ys)
    return {k:cf.sm.fit(x[:,:d],y) for k,d in ARMS.items()}


def update(counts,raw,gold,plans):
    if not any(gold.values()):
        counts['insertion_only'] += 1
        return
    counts.update(eligible=1,multi=int(len(gold)>1),labels=sum(map(len,gold.values())))
    for name,plan in dict(native=raw,**plans).items():
        c = Counter()
        paired.update(c,plan,plans['joint'],gold)
        for k,v in c.items():
            if k.startswith('raw_'):
                counts[name+k[3:]] += int(v)
            if k.endswith(('_wins','_losses')):
                counts['vs_'+name+'_'+k] += int(v)


def screen(root,models,i):
    cases = list(samples(root,i))
    features = np.concatenate([r[2] for r in cases])
    scores = {'lexical':features[:,model.LOCAL-5]}
    for arm,d in ARMS.items():
        scores[arm] = models[arm].predict(features[:,:d],raw_score=True,num_threads=2) if len(features) else []
    counts = Counter()
    pos = 0
    for raw,groups,x,gold in cases:
        plans = {k:model.project(groups,s[pos:pos+len(x)]) for k,s in scores.items()}
        pos += len(x)
        update(counts,raw,gold,plans)
    return counts


def digest(path):
    with path.open('rb') as f:
        return file_digest(f,'sha256').hexdigest()


def main(root,out):
    held = [i for i in range(len(cf.PINS)) if i%4==1]
    learn = [i for i in range(len(cf.PINS)) if i not in held]
    counts = Counter()
    models = fit(root,learn,counts)
    projects = {i:screen(root,models,i) for i in held}
    totals = Counter()
    for c in projects.values():
        totals.update(c)
    result = dict(fit=counts,held=totals,projects=projects,fit_indices=learn,held_indices=held,
                  digests={i:digest(root/f'{i}.data') for i in held+learn})
    with out.open('x') as f:
        json.dump(result,f,indent=2,sort_keys=True)
        f.write('\n')
    print(dict(totals))


if __name__=='__main__':
    main(*map(Path,sys.argv[1:]))
