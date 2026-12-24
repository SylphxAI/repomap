"""Development only: choose read sites independently per retrieved path."""
from collections import Counter, defaultdict
import json
from pathlib import Path
import sys
import traceback
from tempfile import TemporaryDirectory

import numpy as np
import learn, native, paired, regions, short, subject_dev, training, lens
from run import dev, reports
from python_dev import panel


def choices(p, singleton, budget, hits):
    n = len(p)
    opts = set()
    for h in hits:
        opts.add((h['start'], h['end']))
        if h.get('owner'):
            opts.add(tuple(h['owner']))
    opts = {(a,b) for a,b in opts if 1<=a<=b<=n}
    # Points stay inside an owner or a returned text block. Wider reads
    # must be returned scopes, not arbitrary line windows.
    candidates = np.zeros(n, bool)
    for a,b in opts:
        candidates[a-1:b] = True
    chosen = []
    available = p.copy()
    for _ in range(budget):
        point = np.where(candidates, available + 2.5 * singleton * p, -1.)
        i = int(point.argmax()) + 1
        best = (point[i-1], (i,i))
        for a,b in sorted(opts):
            if a<b:
                value = available[a-1:b].sum() / (1 + (b-a+1)/480)
                best = max(best, (value,(a,b)))
        if best[0]<=0:
            break
        a,b = best[1]
        if a==b:
            candidates[a-1] = False
        chosen.append((a,b))
        available[a-1:b] = 0
    return chosen


def predict(model, packed, raw, pool):
    grouped = defaultdict(list)
    budget = Counter(h['path'] for h in raw)
    for h in pool:
        grouped[h['path']].append(h)
    result = raw.copy()
    if not model['coef']:
        return result
    for path,a,b,encoded in packed:
        x = regions._matrix(a,b,encoded)
        dev.require(x.shape[1]==41,'packed width')
        z = x @ model['coef']
        p = np.exp(z-z.max())
        slots = [i for i,h in enumerate(raw) if h['path']==path]
        spans = choices(p/p.sum(),model['singleton'],budget[path],grouped[path])
        if len(slots) == len(spans):
            for i,(lo,hi) in zip(slots,spans):
                result[i] = dict(path=path,start=lo,end=hi)
    return result

def evaluate(model, rows, counts):
    for row in rows:
        raw = row['raw']
        hits = predict(model,row['features'],raw,row['pool'])
        c = counts[row['group']][row['repo']]
        paired.update(c,raw,hits,row['gold'])
        for arm, spans in [('raw',raw),('proposed',hits)]:
            paths=set(h['path'] for h in spans)
            c[arm+'_paths'] += len(paths)
            c[arm+'_complete_in_raw'] += row['gold'].keys()<=paths


def fit(rows):
    return lens.fit(rows)


def main():
    import os
    dev.require(os.getenv('NATIVE') and os.getenv('LENS'),'wrong env')
    binary = Path(sys.argv[1]).resolve(strict=True)
    out = Path(sys.argv[2])
    subject_dev.check_pins()
    with TemporaryDirectory() as tmp:
        cache = Path(tmp)
        train = native.tagged('history_oof',short.history(binary,training.samples(cache),short.TRAIN_SHA),1441)
        train += native.tagged('report_oof',native.collect(binary,reports.samples(cache)),472)
        counts = defaultdict(lambda: defaultdict(Counter))
        for tr,valid in learn.folds(train):
            evaluate(fit(tr),valid,counts)
        model=fit(train)
        (out/'model.json').write_text(json.dumps(model,allow_nan=False)+'\n')
        def test(rows):
            rows=list(rows)
            dev.require(not {r['repo'].lower() for r in train}&{r['repo'].lower() for r in rows},'overlap')
            evaluate(model,rows,counts)
        test(native.diagnostic(binary,cache))
        test(native.tagged('subject_dev',short.history(binary,subject_dev.samples(cache),subject_dev.EXPECTED_SHA256),514))
        test(native.tagged('python_dev',native.collect(binary,panel.samples(cache)),182))
        summary = {}
        for key,groups in counts.items():
            totals = Counter()
            for g in groups.values():
                totals.update(g)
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
