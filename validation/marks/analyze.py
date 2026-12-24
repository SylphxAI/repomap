"""Score only complete D+ panels. One mark per native interval, not their union."""
from collections import Counter
import json
import math
from pathlib import Path
import re
from statistics import median
import sys

from custody import HERE, N, c, checked, require, digest, encode
import score as reads

ARMS = ('native', 'lexical', 'mosaic')
CHECK = ('exact', 'multi_exact', 'exact_all', 'multi_exact_all', 'line', 'overlap_all')


def intervals(hits):
    require(len(hits) <= 100)
    for path, a, b in hits:
        require(re.fullmatch('f[0-9]{6}', path) and type(a) is type(b) is int and 1 <= a <= b)


def check(row, i):
    require(set(row) == {'id', 'repo', 'gold', 'cohort', 'search', 'plans'})
    require(row['id'] == f'm{i+1:03}' and row['repo'] == f'r{i//5+1:02}' and row['cohort'] == 'ABCDEF'[i//80])
    require(1 <= len(row['gold']) <= 5)
    for path, spans in row['gold'].items():
        require(re.fullmatch('f[0-9]{6}', path))
        require(all(type(a) is type(b) is int and 1 <= a <= b for a,b in spans))
    for name in ('search', 'plans'):
        data = row[name]
        if 'error' in data:
            require(set(data) == {'error'} and re.fullmatch('[A-Za-z0-9_]+', data['error']))
            continue
        keys = {'trials', 'first_ms', 'trial_ms', 'rss_samples_mib'} if name == 'search' else {'trials', 'client_ms'}
        require(set(data) == keys and len(data['trials']) == 3)
        for k in keys - {'trials'}:
            times = [data[k]] if k == 'first_ms' else data[k]
            require(len(times) == {'first_ms':1, 'rss_samples_mib':4}.get(k, 3))
            require(all(math.isfinite(x) and x >= 0 for x in times))
    if 'error' in row['search']:
        require('error' in row['plans'])
        return
    for n, hits in enumerate(row['search']['trials']):
        intervals(hits)
        if 'error' not in row['plans']:
            pair = row['plans']['trials'][n]
            require(set(pair) == set(ARMS[1:]))
            for plan in pair.values():
                intervals(plan)
                for (p,a,b),(q,s,t) in zip(hits[:10], plan, strict=True):
                    require(p == q and a <= s <= t <= b)


def trial(row, arm):
    if arm == 'native':
        return row['search'].get('trials', [[]])[0]
    return row['plans']['trials'][0][arm] if 'trials' in row['plans'] else []


def matched(row, arm):
    gold = row['gold']
    hits = trial(row, arm)
    metrics = reads._metrics(reads.projection(hits, gold), [gold[p] for p in sorted(gold)])
    marks = {tuple(x) for x in hits[:10]}
    correct = {(p,a,b) for p,spans in gold.items() for a,b in spans} & marks
    return dict({k:metrics[k] for k in CHECK}, lines=sum(b-a+1 for _,a,b in hits[:10]),
                labels=len(correct), multiline_labels=sum(a < b for _,a,b in correct))


def panel(rows, inference):
    totals = dict(n=len(rows), multi=sum(len(r['gold'])>1 for r in rows),
                  insertion_only=sum(not any(r['gold'].values()) for r in rows),
                  search_errors=sum('error' in r['search'] for r in rows),
                  plan_errors=sum('error' in r['plans'] for r in rows))
    labels = [(a,b) for r in rows for spans in r['gold'].values() for a,b in spans]
    totals.update(labels=len(labels), multiline_labels=sum(a<b for a,b in labels))
    files = Counter()
    for r in rows:
        x = reads._metrics(reads.projection(trial(r,'native'), r['gold']), [r['gold'][p] for p in sorted(r['gold'])])
        files.update({k:x[k] or 0 for k in ('all10','multi10','raw10')})
    totals['shared_files'] = dict(files)
    metrics = {}
    for name in ARMS:
        scores = [matched(r, name) for r in rows]
        metrics[name] = scores
        totals[name] = {k:sum(s[k] or 0 for s in scores) for k in scores[0]}
    if inference:
        for name in ARMS[:2]:
            vs = {}
            for key in CHECK:
                delta = [x[key]-y[key] if x[key] is not None else None
                         for x,y in zip(metrics['mosaic'], metrics[name])]
                vs[key] = reads._paired(rows, delta)
            totals['vs_' + name] = vs
        totals['advance'] = (not totals['search_errors'] and not totals['plan_errors'] and
                             all(totals['vs_' + name]['exact']['ci95_pp'][0] > 0 and
                                 totals['mosaic']['multi_exact'] > totals[name]['multi_exact']
                                 for name in ARMS[:2]))
    return totals


def timing(rows):
    data = {}
    for name, keys in [('search', ('first_ms', 'trial_ms', 'rss_samples_mib')), ('plans', ('client_ms',))]:
        valid = [r[name] for r in rows if 'error' not in r[name]]
        for k in keys:
            xs = sorted(v[k] if k == 'first_ms' else median(v[k]) for v in valid)
            if xs:
                data[k] = dict(n=len(xs), median=median(xs), p95=xs[math.ceil(.95*len(xs))-1])
    return data


def score(rows):
    require(len(rows) == 5*N)
    for i, r in enumerate(rows):
        check(r, i)
    for i in range(0, len(rows), 5):
        require(sum(len(r['gold']) > 1 for r in rows[i:i+5]) == 3)
    return dict(overall=panel(rows, True), timing=timing(rows),
                cohorts={key:panel([r for r in rows if r['cohort']==key], False) for key in 'ABCDEF'},
                bootstrap=dict(seed=reads.SEED, draws=reads.DRAWS, unit='repo', strata='cohort'))


def verify(root):
    hashes = re.findall(r'^([0-9a-f]{64})  (\w+\.jsonl?)$', (HERE / 'RETIRED.md').read_text(), re.M)
    require(len(hashes)==3 and {f for _,f in hashes} == {'manifest.json','results.jsonl','aggregate.json'})
    for sha, f in hashes:
        require(sha == digest((HERE/f).read_bytes()))
    _, manifest = checked(root)
    for x in manifest:
        require(set(x) == {'pin','language','created'})
        pin = x['pin']
        require(set(pin)=={'full_name','head','tasks'} and c.safe_name(pin['full_name']) and c.OID.fullmatch(pin['head']))
        for t in pin['tasks']:
            require(set(t)=={'commit','parent','query','targets','snapshot'})
            require(all(c.OID.fullmatch(t[k]) for k in ('commit','parent')))
            require(all(c.HEX.fullmatch(t[k]) for k in ('query','targets','snapshot')))
    def recorded(base):
        return [json.loads(s) for s in (base/'results.jsonl').read_bytes().splitlines()]
    rows = recorded(root)
    data = score(rows)
    require(encode(data) == (root / 'aggregate.json').read_bytes())
    print('verified manifest, 480 opaque triplets, containment, aggregates, bootstrap')
    if root != HERE:
        original = json.loads((HERE / 'aggregate.json').read_bytes())
        for d in (original, data):
            del d['timing']
        require(original == data)
        for a,b in zip(rows, recorded(HERE), strict=True):
            for r in (a,b):
                for k in ('search','plans'):
                    r[k] = r[k].get('trials', r[k])
            require(a == b)
        print('all trials and aggregates (except timing/RSS) identical to original')


if __name__ == '__main__':
    try:
        verify(Path(sys.argv[1]).resolve() if len(sys.argv)>1 else HERE)
    except Exception as e:
        print('verification failed:', type(e).__name__)
        sys.exit(1)
