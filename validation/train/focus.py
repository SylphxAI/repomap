"""Distinct-file ranking frozen. Compare span policies with a strict budget of ten."""
from collections import Counter
import gzip
import json
from math import log, log1p


def policies(row, model):
    raw = [(h['path'], h['start'], h['end']) for h in row['raw']]
    yield 'raw', raw
    selected = []
    for (p, a, b), points in zip(raw, row['positions'], strict=True):
        selected.append((p, points[0], points[0]) if points else (p, a, b))
    yield 'local', selected
    ranked = []
    prior = []
    learned = model['signed_log1p']
    for r, f in enumerate(row['files'][:10], 1):
        for i, site in enumerate(f['lines'], 1):
            h = (f['path'], site['start'], site['end'])
            x = site['x']
            z = sum(w * (1 if x[k] >= 0 else -1) * log1p(abs(x[k])) for k,w in learned.items())
            z += model['log_width'] * log(1 + h[2] - h[1]) + model['reciprocal_rank']/i
            ranked.append((z - log(r), h))
            if h[1] == h[2]:
                prior.append((r * i, h))
    top = [h for _,h in sorted(ranked,key=lambda p:-p[0])[:10]]
    yield 'learned', top
    yield 'prior', [h for _,h in sorted(prior,key=lambda p:p[0])[:10]]
    blend = list(dict.fromkeys(raw[:5] + top + raw))
    yield 'blend', blend[:10]


def score(rows, model):
    counts = {}
    for row in rows:
        gold = {(p,a,b) for p,ranges in row['gold'].items() for a,b in ranges}
        if not gold:
            continue
        for name, hits in policies(row,model):
            assert len(hits)<=10
            exact = gold.intersection(hits)
            overlap = {(p,a,b) for p,a,b in gold if any(p==q and a<=j and b>=i for q,i,j in hits)}
            for k in ['all'] + (['multi'] if len(row['gold'])>1 else []):
                counts.setdefault(name+'_'+k,Counter()).update(queries=1,exact_any=bool(exact),exact_all=exact==gold,
                    overlap_any=bool(overlap),overlap_all=overlap==gold,intervals=len(gold),exact=len(exact),overlap=len(overlap),
                    predicted_lines=sum(b-a+1 for _,a,b in hits))
    return counts


def results(path,model):
    with gzip.open(path,'rt') as f:
        return score(map(json.loads,f),json.loads(model.read_bytes())['span'])
