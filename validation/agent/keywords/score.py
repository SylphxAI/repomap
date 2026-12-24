"""Audit lookup, exact requests and all raw outcomes. Export redacted witnesses."""
import argparse
from collections import Counter, defaultdict
import json
from pathlib import Path
import random
from tempfile import TemporaryDirectory

import migration as m
from panel import f, tools

OUT=Path('receipts')
ARMS=tools.ARMS


def require(condition):
    if not condition:raise ValueError('bad receipt')


def hash_json(value):return f.digest(f.encode(value))


def redact(old,new):
    files,panel,h=m.controls()
    run=m.RUN
    meta=json.loads((run/'meta.json').read_bytes())
    require(meta['sample_sha']==h==m.SAMPLE and meta['model']==m.MODEL)
    require(hash_json(files)==meta['files_sha'])
    binaries=dict(old=old,new=new)
    for a,path in binaries.items():require(meta[a]==f.digest(Path(path).read_bytes()))
    modules={p:i for i,p in enumerate(sorted(set(t['file'] for t in panel)))}
    rows=[];responses=set()
    raw=(run/'raw.jsonl').read_bytes()
    with TemporaryDirectory() as d:
        tools.RUN=Path(d)
        fresh=m.schedule(files,panel,binaries)
        for r,q in zip(map(json.loads,raw.splitlines()),fresh,strict=True):
            require(all(r[k]==q[k] for k in ('task','arm','source','ids')))
            i=r['task'];t=panel[i];task,sites=m.project(t)
            gold=[j for j,s in enumerate(sites) if s in t['gold']]
            edits={};events=[]
            for e in r['events']:
                resp=e['response'];ids=e['ids']
                require(resp['id'] not in responses);responses.add(resp['id'])
                require(m.request(task,sites,ids,i)==e['request'])
                actions=m.actions(task,sites,ids,resp)
                edits.update(actions)
                u=resp['usage'];require(u['total_tokens']==u['prompt_tokens']+u['completion_tokens'])
                invalid=any(v is None for v in actions.values())
                word=resp['choices'][0]['message']['content'].partition(' ')[0]
                start=None if invalid else task['names'].index(word)
                events.append(dict(ids=ids,start=start,selected=[j for j,v in actions.items() if v],
                                   prompt=u['prompt_tokens'],generated=u['completion_tokens'],ms=e['ms'],
                                   request=hash_json(e['request']),response=hash_json(resp)))
            require(r['outcome']==tools.judge(t,sites,files,edits))
            rows.append(dict(task=i,module=modules[t['file']],group=t['stratum'],arm=r['arm'],
                             n=len(sites),gold=gold,keep=task['keep'],width=len(task['names']),
                             menu=r['ids'],events=events,outcome=r['outcome'],lookup_ms=r['lookup_ms'],
                             source=r['source'],tool=hash_json(r['tool'])))
    validate(rows)
    payload=b''.join(f.encode(r)+b'\n' for r in rows)
    meta.update(raw_sha=f.digest(raw),rows_sha=f.digest(payload))
    OUT.mkdir(exist_ok=True)
    (OUT/'meta.json').write_bytes(f.encode(meta)+b'\n')
    (OUT/'events.jsonl').write_bytes(payload)


def validate(rows):
    require(len(rows)==418*3)
    seen=set();info={};prompts={};responses=set()
    for r in rows:
        i=r['task'];a=r['arm'];k=(i,a)
        require(i in range(418) and a in ARMS and k not in seen);seen.add(k)
        label=tuple(r[k] for k in ('group','module','n','gold','keep','width'))
        require(info.setdefault(i,label)==label)
        menu=r['menu'];gold=set(r['gold'])
        require(menu and menu==sorted(set(menu)) and set(menu)|gold<=set(range(r['n'])))
        require(a!='rg' or len(menu)==r['n'])
        require([e['ids'] for e in r['events']]==m.batches(menu))
        require(0<=r['keep']<r['width'])
        valid=True;edited=set()
        for e in r['events']:
            j=tuple(e['ids']);s=e['start'];chosen=set(e['selected'])
            require(chosen<=set(j) and len(chosen)==len(e['selected']))
            require(e['prompt']>0 and 0<=e['generated']<=48)
            require(prompts.setdefault((i,j),e['request'])==e['request'])
            require(e['response'] not in responses);responses.add(e['response'])
            require((s is None and not chosen) or s in range(r['width']))
            valid &= s is not None and (not chosen or s==r['keep'])
            edited.update(chosen)
        require((valid and edited==gold)==(r['outcome']=='pass'))
    require(Counter(t[0] for t in info.values())==dict(multi=9,single=79,simple=330))


def totals(rows):
    c=Counter();c['tasks']=len(rows)
    for r in rows:
        gold=set(r['gold']);events=r['events'];sites=set(r['menu'])
        c['source:'+r['source']]+=1;c['result:'+r['outcome']]+=1
        c['solved']+=int(r['outcome']=='pass')
        c['ideal_edit_all']+=sites==gold;c['cover']+=gold<=sites
        c['required']+=len(gold);c['visible']+=len(gold&sites);c['offered']+=len(sites)
        for e in events:
            c['calls']+=1;c['prompt']+=e['prompt'];c['generated']+=e['generated']
            c['tokens']+=e['prompt']+e['generated'];c['selections']+=len(e['selected'])
            c['correct_edit']+=len(set(e['selected'])&gold)*(e['start']==r['keep'])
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
    parser=argparse.ArgumentParser()
    parser.add_argument('--export',nargs=2,metavar=('OLD','NEW'))
    args=parser.parse_args()
    if args.export:redact(*args.export)
    raw=(OUT/'events.jsonl').read_bytes();meta=json.loads((OUT/'meta.json').read_bytes())
    require(f.digest(raw)==meta['rows_sha'] and meta['sample_sha']==m.SAMPLE and meta['model']==m.MODEL)
    rows=list(map(json.loads,raw.splitlines()));validate(rows)
    print(json.dumps(dict(summarize(rows)),sort_keys=True,indent=2))
