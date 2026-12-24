"""Redact raw local receipts; recompute summaries from redacted events alone."""
from collections import Counter, defaultdict
import json
from pathlib import Path
import random
import sys

from experiment import ARMS, RUN, SAMPLE, action, judge
from frame import describe, digest, encode, library, sample

OUT=Path('receipts')


def require(condition):
    if not condition:raise ValueError('bad receipt')


def redact():
    files,defs,calls=library();panel=sample(files,defs,calls)
    meta=json.loads((RUN/'meta.json').read_bytes())
    require(meta['sample_sha']==SAMPLE==digest(encode(list(map(describe,panel)))))
    require(digest(encode(files))==meta['files_sha'])
    modules={p:i for i,p in enumerate(sorted(set(t['file'] for t in panel)))}
    rows=[]
    raw=(RUN/'raw.jsonl').read_bytes()
    ids=set()
    for r in map(json.loads,raw.splitlines()):
        i=r['task'];t=panel[i];arm=r['arm']
        sites=[(p,c) for p,c,_ in t['sites']]
        gold=[j for j,s in enumerate(sites) if s in t['gold']]
        edits={};events=[]
        for e in r['events']:
            j=e['id']; choice=action(e)
            require(j not in edits and 0<=j<len(sites))
            edits[j]=choice
            u=e['response']['usage'];require(u['total_tokens']==u['prompt_tokens']+u['completion_tokens'])
            require(e['request']['seed']==3840+i*20+j)
            ident=e['response']['id'];require(ident not in ids);ids.add(ident)
            expected=describe(t)['names'][t['keep']:len(sites[j][1].args)] if j in gold else []
            status='invalid' if choice is None else 'skip' if not choice else 'edit'
            events.append(dict(site=j,status=status,correct=choice==expected,
                               prompt=u['prompt_tokens'],generated=u['completion_tokens'],ms=e['ms'],
                               request=digest(encode(e['request'])),response=digest(encode(e['response']))))
        require(r['outcome']==judge(t,sites,files,edits))
        rows.append(dict(task=i,module=modules[t['file']],group=t['stratum'],arm=arm,
                         n=len(sites),gold=gold,events=events,outcome=r['outcome'],lookup_ms=r['lookup_ms'],
                         source=r['source'],tool=digest(encode(r['tool']))))
    validate(rows)
    payload=b''.join(encode(r)+b'\n' for r in rows)
    meta.update(raw_sha=digest(raw),rows_sha=digest(payload))
    OUT.mkdir(exist_ok=True)
    (OUT/'meta.json').write_bytes(encode(meta)+b'\n')
    (OUT/'events.jsonl').write_bytes(payload)


def validate(rows):
    require(len(rows)==84*3)
    seen=set();info={};prompts={};responses=set()
    for r in rows:
        i=r['task'];a=r['arm'];k=(i,a)
        require(i in range(84) and a in ARMS and k not in seen); seen.add(k)
        label=(r['module'],r['group'],r['n'],r['gold'])
        require(info.setdefault(i,label)==label)
        sites=set();valid=True
        for e in r['events']:
            j=e['site'];s=e['status'];g=j in r['gold']
            require(j in range(r['n']) and j not in sites and s in ('skip','edit','invalid'))
            require(e['prompt']>0 and 0<e['generated']<=40)
            require(prompts.setdefault((i,j),e['request'])==e['request'])
            require(e['response'] not in responses);responses.add(e['response'])
            require(not e['correct'] or s==('edit' if g else 'skip'))
            valid &= e['correct'];sites.add(j)
        require(sites and (a!='rg' or len(sites)==r['n']))
        require(bool(valid and set(r['gold'])<=sites)==(r['outcome']=='pass'))
    require(Counter(t[1] for t in info.values())==dict(multi=24,single=40,simple=20))


def totals(rows):
    c=Counter();c['tasks']=len(rows)
    for r in rows:
        gold=set(r['gold']);events=r['events'];sites={e['site'] for e in events}
        c['source:'+r['source']]+=1;c['result:'+r['outcome']]+=1
        c['solved']+=int(r['outcome']=='pass')
        c['ideal_edit_all']+=sites==gold;c['cover']+=gold<=sites
        c['required']+=len(gold);c['visible']+=len(gold&sites)
        for e in events:
            c['calls']+=1;c['prompt']+=e['prompt'];c['generated']+=e['generated']
            c['tokens']+=e['prompt']+e['generated'];c['action:'+e['status']]+=1
            c['correct_edit' if e['site'] in gold else 'correct_skip']+=e['correct']
    return dict(c)


def compare(data,other,boot):
    values=defaultdict(list)
    counts=Counter()
    for i in sorted(data['new']):
        r=data['new'][i];s=data[other][i]
        d=(r['outcome']=='pass')-(s['outcome']=='pass')
        counts[('tie','win','loss')[d]]+=1
        values[r['module']].append((d,totals([r])['tokens'],totals([s])['tokens']))
    def delta(modules):
        rows=[v for m in modules for v in values[m]]
        diff,x,y=map(sum,zip(*rows))
        return round(100*diff/len(rows),3),round(100*(1-x/y),3)
    groups=sorted(values)
    means=delta(groups)
    result=dict(counts,modules=len(groups),solve_pp=means[0],saving_pct=means[1])
    if boot:
        rng=random.Random(3840)
        trials=[delta(rng.choices(groups,k=len(groups))) for _ in range(10000)]
        result['ci95']=[[sorted(v)[k] for k in (249,9749)] for v in zip(*trials)]
    return result


def summarize(rows):
    for group in ('primary','multi','single','simple','pooled'):
        data={a:{} for a in ARMS}
        for r in rows:
            if group in ('pooled',r['group']) or group=='primary' and r['group']!='simple':
                data[r['arm']][r['task']]=r
        yield group,dict(arms={a:totals(list(data[a].values())) for a in ARMS},
                         vs={a:compare(data,a,group=='primary') for a in ('old','rg')})


if __name__=='__main__':
    if sys.argv[1:]==['redact']:redact()
    raw=(OUT/'events.jsonl').read_bytes();meta=json.loads((OUT/'meta.json').read_bytes())
    require(digest(raw)==meta['rows_sha'] and meta['sample_sha']==SAMPLE)
    rows=list(map(json.loads,raw.splitlines()));validate(rows)
    print(json.dumps(dict(summarize(rows)),sort_keys=True,indent=2))
