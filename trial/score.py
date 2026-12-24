"""Pure offline reduction of locked predictions. Run with Python 3.12 without -O."""
from collections import Counter
from pathlib import Path
import json
import math
import re
import sys

from panel import sha

ENGINES = ('candidate', 'v2', 'aider', 'rg', 'scip')
HERE = Path(__file__).resolve().parent


def tails(ns):
    ordered = sorted(ns)
    return {f'p{p}_ms': ordered[math.ceil(p*len(ordered)/100)-1]/1e6 if ordered else None for p in (50,99)}


def top(row):
    return set(list(dict.fromkeys(row.get('paths',[])))[:10])


def validate(row):
    if 'error' in row:
        assert row['error'] and set(row).issubset({'id','error'})
        return
    assert row['ns'] > 0 and isinstance(row['paths'],list)
    assert all(isinstance(s,str) and s for s in row['paths'])
    assert row['bytes'] >= row['tokens'] >= 0 and isinstance(row['contains'],bool)
    assert re.fullmatch('[a-f0-9]{64}',row['sha'])


def summarize(tasks, rows, sessions, candidate):
    hits = [set(t['gold']) <= top(r) for t,r in zip(tasks,rows,strict=True)]
    wins = sum(hits)
    tokens = sum(r.get('tokens',0) for r in rows)
    valid = [r for r in rows if 'ns' in r]
    exact = [r for r,h in zip(rows,hits) if h and r['contains']]
    out = dict(n=len(tasks), all10=wins, any10=sum(bool(top(r).intersection(t['gold'])) for t,r in zip(tasks,rows)),
               returned=len(valid), failures=dict(Counter(r['error'] for r in rows if 'error' in r)),
               warm_failures=sum('ns' not in s.get('warm',{}) for s in sessions),
               init=tails(s['init_ns'] for s in sessions if 'init_ns' in s),
               warm=tails(s['warm']['ns'] for s in sessions if 'ns' in s.get('warm',{})),
               responses=tails(r['ns'] for r in valid),
               hits=tails(r['ns'] for r,h in zip(rows,hits) if h),
               output_tokens=tokens, output_bytes=sum(r['bytes'] for r in valid),
               tokens_per_return=tokens/len(valid) if valid else None,
               tokens_per_all=tokens/wins if wins else None,
               peak_rss_bytes=max(s['peak'] for s in sessions))
    if 'language' in tasks[0]:
        def split(use):
            which = [h for t,h in zip(tasks,hits) if use(t)]
            return dict(n=len(which),all10=sum(which))
        out['groups'] = {'multi':split(lambda t: len(t['gold'])>1),
                         'components':split(lambda t:t['components']),
                         **{lang:split(lambda t:t['language']==lang) for lang in sorted({t['language'] for t in tasks})}}
    else:
        out.update(contains=sum(r['contains'] for r in valid), path_and_contains=len(exact),
                   exact_hits=tails(r['ns'] for r in exact))
    pairs = [int(set(t['gold']) <= top(c))-h for t,c,h in zip(tasks,candidate,hits,strict=True)]
    out['candidate_wtl'] = [pairs.count(x) for x in (1,0,-1)]
    return out


def score(directory):
    assert __debug__
    tag = json.loads((HERE/'seal.json').read_bytes())
    manifest = (directory/'manifest.json').read_bytes()
    raw = (directory/'results.jsonl').read_bytes()
    lock = json.loads((directory/'lock.json').read_bytes())
    assert sha(manifest) == tag['manifest'] and sha(raw) == lock['sha256']
    data = json.loads(manifest)
    loc, edits = data['localization'], data['scale']['edits']
    assert len(loc)==tag['n'] and len(edits)==100
    costs = json.loads((directory/'inputs.json').read_bytes())
    assert len(costs)==len(loc)+len(edits) and set(costs)=={t['id'] for t in loc+edits}
    groups = [(t['id'],t['projection'],[t]) for t in loc]+[('scale',data['scale']['projection'],edits)]
    raw_sessions = raw.splitlines()
    assert len(raw_sessions)==len(groups)*len(ENGINES)
    records = iter(map(json.loads,raw_sessions))
    result = {}
    prior = ''
    for i,(ident,projection,tasks) in enumerate(groups):
        for engine in ENGINES[i%5:]+ENGINES[:i%5]:
            s = next(records)
            assert (s['session'],s['projection'],s['engine'])==(ident,projection,engine)
            assert prior<=s['start']<=s['end']<=lock['locked'] and min(s['peak'],s['samples'])>0
            prior = s['end']
            if 'warm' in s:
                validate(s['warm'])
            else:
                assert s['failure']
            answers = s['rows']
            assert len(answers)<=len(tasks)
            for task,r in zip(tasks,answers):
                assert r['id']==task['id']
                validate(r)
            for task in tasks[len(answers):]:
                answers.append(dict(id=task['id'],error=s['failure']))
            result[ident,engine] = s
    summary = {}
    for workload,tasks,ids in [('localization',loc,[t['id'] for t in loc]),('edits',edits,['scale'])]:
        def rows(engine):
            return [r for ident in ids for r in result[ident,engine]['rows']]
        summary[workload] = {engine:summarize(tasks,rows(engine),[result[ident,engine] for ident in ids],rows('candidate'))
                             for engine in ENGINES}
        summary[workload]['input_tokens'] = dict(zip(('query','buffer'),map(sum,zip(*(costs[t['id']] for t in tasks)))))
    return summary


if __name__ == '__main__':
    print(json.dumps(score(Path(sys.argv[1])),indent=2,sort_keys=True,allow_nan=False))
