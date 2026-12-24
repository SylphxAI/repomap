"""Replay against the same binaries, verify the schedule, redact and estimate."""
from collections import defaultdict
import json
from pathlib import Path
import random
import subprocess as sp
import sys

from experiment import ARMS, MODEL, PANEL, decode, digest, encode, load, observe, schedule, source


def score(d,old,new):
    panel = load(d)
    meta = json.loads((d/'meta').read_bytes())
    if meta != dict(model=MODEL,panel=PANEL,old=digest(Path(old).read_bytes()),new=digest(Path(new).read_bytes())):
        raise ValueError('binaries')
    results = []
    with sp.Popen(['node','judge.cjs'], stdin=sp.PIPE, stdout=sp.PIPE) as judge, (d/'raw').open('rb') as raw:
        for (i,c,t,arm), line in zip(schedule(panel),raw,strict=True):
            record = json.loads(line)
            response = record.pop('response')
            replay = observe(i,source(c['before']),t,arm,old,new)
            if encode(replay)!=encode(record):
                raise ValueError('replay',i,arm)
            ids = record['ids']
            edit = {}
            prompt = completion = 0
            truncated = False
            if ids:
                edit = decode(ids,response)
                usage = response['usage']
                prompt = usage['prompt_tokens']
                completion = usage['completion_tokens']
                truncated = response['choices'][0]['finish_reason']=='length'
                if prompt<=0 or completion<0 or prompt+completion!=usage['total_tokens']:
                    raise ValueError('usage')
            elif response is not None:
                raise ValueError('extra call')
            judge.stdin.write(encode(dict(c=c,**edit))+b'\n')
            judge.stdin.flush()
            verdict = json.loads(judge.stdout.readline())
            if verdict['solved']!=(verdict['exact'] and verdict['clean'] and verdict['valid']):
                raise ValueError('judge')
            results.append(dict(i=i,package=digest(c['pkg'].encode()),arm=arm,
                                sha256=digest(line),menu=digest(encode(ids)),rows=len(ids),
                                hits=len(record['spans']),error=record['error'],prompt=prompt,
                                completion=completion,truncated=truncated,**verdict))
        judge.stdin.close()
        if judge.wait():
            raise ValueError('judge exit')
    return dict(meta=meta,rows=results)


def summarize(data):
    by = defaultdict(dict)
    groups = defaultdict(list)
    for r in data['rows']:
        a,i = r['arm'],r['i']
        if i in by[a]:
            raise ValueError('duplicate')
        by[a][i] = r
        if a=='focus':
            groups[r['package']].append(i)
    if (set(by)!=set(ARMS) or len(groups)!=35 or any(set(by[a])!=set(range(48)) for a in ARMS)
            or any(by[a][i]['package']!=pkg for pkg,ids in groups.items() for i in ids for a in ARMS)):
        raise ValueError('pairing')
    out = {}
    for a,items in by.items():
        rows = list(items.values())
        s = out[a] = {k:sum(r[k] for r in rows) for k in (
            'valid','clean','exact','solved','prompt','completion','truncated')}
        s.update(empty=sum(not r['rows'] for r in rows), errors=sum(bool(r['error']) for r in rows),
                 total=s['prompt']+s['completion'], no_hits=sum(not r['hits'] for r in rows) if a in ('context','focus') else None)
    comparisons = {}
    for a in ARMS[:-1]:
        delta = [by['focus'][i]['solved']-by[a][i]['solved'] for i in range(48)]
        clusters = [(sum(delta[i] for i in ids),len(ids)) for ids in groups.values()]
        rng = random.Random(3840)
        estimates = []
        for _ in range(20000):
            sample = [rng.choice(clusters) for _ in clusters]
            estimates.append(100*sum(x for x,n in sample)/sum(n for x,n in sample))
        estimates.sort()
        lo,hi = estimates[499],estimates[19499]
        saved = 1-out['focus']['total']/out[a]['total']
        comparisons[a] = dict(wins=delta.count(1),losses=delta.count(-1),ties=delta.count(0),
                              same_menu=sum(by['focus'][i]['menu']==by[a][i]['menu'] for i in range(48)),
                              solve_pp=round(100*sum(delta)/48,3),ci95=[round(lo,3),round(hi,3)],
                              savings_pct=round(100*saved,3),joint=lo>0 and saved>=0.30 and sum(delta)>0)
    return dict(arms=out,focus_vs=comparisons,passed=all(comparisons[a]['joint'] for a in ['lexical','context']))


if __name__=='__main__':
    path = Path('episodes.json')
    if len(sys.argv)>1:
        obj = score(Path(sys.argv[1]),*sys.argv[2:])
        with path.open('xb') as f:
            f.write(encode(obj)+b'\n')
    print(json.dumps(summarize(json.loads(path.read_bytes())),indent=2,sort_keys=True))
