"""Development only. Allocate a short reading list across likely edit sites."""
from base64 import b64encode
from collections import Counter, defaultdict
import json
from pathlib import Path
import sys
import traceback
from tempfile import TemporaryDirectory

import numpy as np
import learn, native, paired, regions, short, subject_dev, training
from run import dev, reports
from python_dev import panel


def features(src, q, title, tf, quoted, hits):
    n = len(src)
    x = regions._rows(src, q, title, tf, quoted)
    # Keep both the retrieved evidence and proximity. Distinguish an enclosing
    # symbol from a unique line anchor and from the definition line itself.
    loc = np.arange(1, n+1)
    hybrid = np.zeros((n, 6), dtype=float)
    for rank, (a,b) in enumerate(hits):
        d = np.maximum(0, np.maximum(a-loc,loc-b))
        local = np.column_stack((d == 0, loc == a, (d == 0)/(b-a+1)**.5,
                                 1/(1+d), 12/(12+d), 1/(1+abs(loc-a))))
        hybrid = np.maximum(hybrid, local / (rank+1)**.5)
    # Multiscale lexical density, useful when the edited operation itself
    # shares few terms with the report but nearby statements are distinctive.
    def vicinity(radius):
        vals = np.pad(x[:, :3].astype(float), ((radius,radius),(0,0)))
        return np.lib.stride_tricks.sliding_window_view(vals,2*radius+1,axis=0).max(axis=-1)
    return np.column_stack((x, np.rint(32*hybrid).astype('u1'), vicinity(2), vicinity(12))).astype("u1")


def capture(q, files, raw):
    q = q[:16384]
    title = set(regions._terms(q.partition('\n')[0]))
    tf = Counter(regions._terms(q))
    quoted = set(regions._terms(' '.join(q.split('`')[1::2])))
    grouped = defaultdict(list)
    for h in raw:
        grouped[h['path']].append((h['start'], h['end']))
    out = []
    for path, hits in grouped.items():
        text = files[path]
        if len(text)>1<<20 or text.count(b'\n')>2048:
            continue
        lines = text.removesuffix(b'\n').split(b'\n')
        if not 2 <= len(lines) <= 2048 or any(not 1<=a<=b<=len(lines) for a,b in hits):
            continue
        src = [s[:192].decode('utf-8','replace') for s in lines]
        x = features(src,q,title,tf,quoted,hits)
        out.append((path,1,len(lines),b64encode(x.tobytes()).decode('ascii')))
    return out


def next_hit(p, single, original, chosen):
    # One utility unit for covering the target. Three for correctly singling
    # out an actionable line. Penalize lengthy reads, especially huge classes.
    used = set(chosen)
    if p is None:
        return next(((1/(1+i),h) for i,h in enumerate(original) if h not in used),(0,None))
    uncovered = p.copy()
    point = (3*single)*p
    for a,b in chosen:
        uncovered[a-1:b] = 0
        if a==b:
            point[a-1] = -1
    point += uncovered
    i = int(point.argmax()) + 1
    best = (point[i-1], (i,i))
    prefix = np.cumsum(np.r_[0.,uncovered])
    def value(mass,length):
        return mass / (1 + length/240)
    cap = min(len(p), sum(b-a+1 for a,b in original))
    for w in (8,24,64):
        if w <= cap:
            mass = prefix[w:] - prefix[:-w]
            j = int(mass.argmax())
            best = max(best, (value(mass[j], w), (j+1,j+w)))
    for a,b in original:
        best = max(best, (value(prefix[b]-prefix[a-1], b-a+1), (a,b)))
    return best if best[0]>1e-10 else (0,None)


def predict(model, packed, raw):
    if not model['coef'] or not raw:
        return raw
    group = defaultdict(list)
    for h in raw:
        group[h['path']].append((h['start'], h['end']))
    ps = {}
    for path,a,b,encoded in packed:
        z = np.einsum('ij,j->i',regions._matrix(a,b,encoded),model['coef'])
        p = np.exp(z-z.max())
        ps[path] = p/p.sum()
    paths = list(group)
    chosen = defaultdict(list)
    out = []
    # First four paths each get a result. Thereafter make one more path
    # eligible per new path explored. At most three items on a single path.
    options = [next_hit(ps.get(f),model['singleton'],group[f],[]) for f in paths]
    k = 0
    while len(out)<len(raw):
        j = k if k < min(4,len(paths)) else max(range(min(k+1,len(paths))),
                                                   key=lambda i: options[i][0]/(1+i))
        gain, hit = options[j]
        if not gain:
            break
        k = max(k,j+1)
        path = paths[j]
        chosen[path].append(hit)
        out.append(dict(path=path,start=hit[0],end=hit[1]))
        options[j] = (next_hit(ps.get(path),model['singleton'],group[path],chosen[path])
                      if len(chosen[path])<3 else (0,None))
    return out


def evaluate(model, rows, counts):
    for row in rows:
        raw = row['raw']
        hits = predict(model,row['features'],raw)
        c = counts[row['group']][row['repo']]
        paired.update(c,raw,hits,row['gold'],prefix=True)
        for arm, spans in [('raw',raw),('proposed',hits)]:
            paths=set(h['path'] for h in spans)
            c[arm+'_paths'] += len(paths)
            c[arm+'_complete_in_raw'] += row['gold'].keys()<=paths


def fit(rows):
    return regions.fit([(r['features'],r['gold']) for r in rows])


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
