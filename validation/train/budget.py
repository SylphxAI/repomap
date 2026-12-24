"""Constrain each read plan to the original per-request line and path budget."""
from collections import Counter, defaultdict
import hashlib
import json
from pathlib import Path
import sys
import traceback
from tempfile import TemporaryDirectory

import numpy as np
import native, paired, regions, short, subject_dev
from run import dev
from python_dev import panel


def length(plan):
    return sum(b-a+1 for a,b in plan)


def offers(p, single, original, pool):
    # Spend the last slot(s) pointing to likely edits. Compare keeping a
    # surrounding declaration (any candidate for that file) vs one more point.
    regions = set(original)
    for h in pool:
        regions.add((h['start'], h['end']))
        if h.get('owner'):
            regions.add(tuple(h['owner']))
    valid = sorted((a,b) for a,b in regions if 1<=a<=b<=len(p))
    mask = np.zeros(len(p),bool)
    for a,b in valid:
        mask[a-1:b] = True
    points = 1+np.argsort(-np.where(mask,p,-1),kind='stable')[:min(len(original),mask.sum())]
    best = [(int(i),int(i)) for i in points]
    if len(best)<len(original):
        return [(length(original),0.,original)]
    def bid(plan):
        covered = np.zeros(len(p),bool)
        exact = 0.
        for a,b in plan:
            covered[a-1:b] = True
            if a==b:
                exact += single*p[a-1]
        cost = length(plan)
        value = p[covered].sum() / (1 + cost/480) + 2.5*exact
        return cost, value, plan
    options = [bid(best)]
    if len(set(original))==len(original):
        options.append(bid(original))
    for a,b in valid:
        if a<b:
            options.append(bid([(a,b)] + best[:-1]))
    return options


def frontier(groups, cap):
    # Only keep combinations not dominated in both utility and cost.
    live = [(0,0.,[])]
    for i,group in enumerate(groups,1):
        states = {}
        for spent,total,plan in live:
            for cost,value,chosen in group:
                price = spent+cost
                if price>cap:
                    continue
                score = total + value/i
                if price not in states or score>states[price][0]:
                    states[price] = (score,plan+[chosen])
        peak = -1.
        live = []
        for price,(score,plan) in sorted(states.items()):
            if score>peak:
                live.append((price,score,plan))
                peak = score
    return live[-1][2]


def predict(model, packed, raw, pool):
    groups = defaultdict(list)
    candidates = defaultdict(list)
    for h in raw:
        groups[h['path']].append((h['start'], h['end']))
    for h in pool:
        candidates[h['path']].append(h)
    menus = {k:[(length(g),0.,g)] for k,g in groups.items()}
    for path,a,b,encoded in packed:
        x = regions._matrix(a,b,encoded)
        dev.require(x.shape[1]==41,'packed width')
        z = x @ model['coef']
        p = np.exp(z-z.max())
        menus[path] = offers(p/p.sum(),model['singleton'],groups[path],candidates[path])
    cap = sum(map(length,groups.values()))
    plan = frontier(menus.values(),cap)
    dev.require(sum(map(length,plan))<=cap,'overspend')
    choices = dict(zip(groups,map(iter,plan),strict=True))
    out = []
    for h in raw:
        a,b = next(choices[h['path']])
        out.append(dict(path=h['path'],start=a,end=b))
    return out


def main():
    binary = Path(sys.argv[1]).resolve(strict=True)
    out = Path(sys.argv[2])
    subject_dev.check_pins()
    root = Path('results/51567104721')
    data = (root/'model.json').read_bytes()
    dev.require(hashlib.sha256(data).hexdigest()=='b3a311cb9ca8c8d7e5bfee8cd3467c8cfcee1a9abbcd0cd85fb55c5d01b9b1d4','weights')
    model = json.loads(data)
    prior = json.loads((root/'summary.json').read_text())
    counts = defaultdict(lambda: defaultdict(Counter))
    with TemporaryDirectory() as tmp:
        cache = Path(tmp)
        rows = list(native.diagnostic(binary,cache))
        dev.require(len(rows)==164,'diagnostic drift')
        rows += native.tagged('subject_dev',short.history(binary,subject_dev.samples(cache),subject_dev.EXPECTED_SHA256),514)
        rows += native.tagged('python_dev',native.collect(binary,panel.samples(cache)),182)
        for row in rows:
            raw = row['raw']
            hits = predict(model,row['features'],raw,row['pool'])
            c = counts[row['group']][row['repo']]
            paired.update(c,raw,hits,row['gold'])
            for arm, spans in [('raw',raw),('proposed',hits)]:
                paths=set(h['path'] for h in spans)
                c[arm+'_paths'] += len(paths)
                c[arm+'_complete_in_raw'] += row['gold'].keys()<=paths
        summary = {}
        for key,groups in counts.items():
            totals = Counter()
            for g in groups.values():
                totals.update(g)
            for k,val in prior[key].items():
                if k.startswith('raw_') or k in ('eligible','labels','multi'):
                    dev.require(totals[k]==val,'control drift')
            for name in ['exact','overlap']:
                delta = [g[name+'_wins']-g[name+'_losses'] for g in groups.values()]
                totals[name+'_better_repos'] = sum(d>0 for d in delta)
                totals[name+'_worse_repos'] = sum(d<0 for d in delta)
            summary[key]=totals
        (out/'summary.json').write_text(json.dumps(summary,indent=2,allow_nan=False)+'\n')


if __name__=='__main__':
    try:
        main()
    except Exception as e:
        frame=traceback.extract_tb(e.__traceback__)[-1]
        raise SystemExit(f'{type(e).__name__} at {Path(frame.filename).name}:{frame.lineno}') from None
