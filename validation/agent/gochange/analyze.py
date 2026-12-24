"""Verify raw receipts and export non-text events, or audit already exported data."""
import collections
import json
from pathlib import Path
import random
import sys

import trial

OUT=Path('receipts')
PANEL='647a93729ccd2fd7f08d23402f30d92f2d611f5594b6b64753869d60de440bbe'


def redact(result,t):
    row={k:v for k,v in result.items() if k!='events'}
    ids=row['ids']
    root=trial.RUN/'src'/t['Package'].replace('/','_')
    events=row['events']=[]
    feedback=''
    for i,e in enumerate(result['events']):
        prompt=trial.prompt(root,t,ids,feedback)
        assert e['request']['messages']==[dict(role='user',content=prompt)]
        assert e['edits']==trial.decode(e,ids)
        r=e['response']
        c=r['choices'][0]
        summary=dict(prompt_sha=trial.digest(prompt.encode()),usage=r['usage'],ms=e['ms'],
                     finish=c['finish_reason'],action=c['message']['content'],edits=e['edits'])
        if 'report' in e:
            report=e['report']
            summary.update(passed=report['Pass'],report_sha=trial.digest(trial.encode(report)))
            feedback=(f"Previous selection {summary['action']} failed: "
                      f"{report['File']}:{report['Line']}: {report['Msg'][:160]}\nTry a replacement selection. ")
        events.append(summary)
    return row


def export():
    src=trial.RUN
    panel=json.loads((src/'panel.json').read_bytes())
    meta=json.loads((src/'meta.json').read_bytes())
    assert trial.digest(trial.encode(panel))==meta['sample_sha']==PANEL
    raw=(src/'raw.jsonl').read_bytes()
    meta['raw_sha']=trial.digest(raw)
    rows=[redact(r,panel[r['id']]) for r in map(json.loads,raw.splitlines())]
    assert len(rows)==len(panel)*3
    OUT.mkdir(exist_ok=True)
    for file,obj in [('meta',meta),('panel',panel),('events',rows)]:
        (OUT/f'{file}.json').write_bytes(trial.encode(obj)+b'\n')


def stats(r,t):
    events=r['events']
    ids=r['ids']
    assert ids==sorted(set(ids)) and set(ids)<=set(range(len(t['Sites'])))
    if r['arm']=='rg': assert ids==list(range(len(t['Sites'])))
    for e in events:
        u=e['usage']
        assert u['total_tokens']==u['prompt_tokens']+u['completion_tokens'] and u['prompt_tokens']>0
        choice=dict(finish_reason=e['finish'],message=dict(content=e['action']))
        assert e['edits']==trial.decode(dict(response=dict(choices=[choice])),ids)
        assert ('passed' in e)==(e['edits'] is not None)
    assert len(events)==1+int(bool(ids) and events[0].get('passed') is False)
    def solved(e): return e.get('passed',False) and e['edits']==t['Hits'] and 'error' not in r
    return dict(solve=solved(events[-1]),first=solved(events[0]),invalid=events[-1]['edits'] is None,
                visible=set(ids)>=set(t['Hits']),auto=ids==t['Hits'],error='error' in r,empty=not ids,
                calls=len(events),prompt=sum(e['usage']['prompt_tokens'] for e in events),
                output=sum(e['usage']['completion_tokens'] for e in events),
                tokens=sum(e['usage']['total_tokens'] for e in events))


def compare(data,other,panel,indices,treatment='impact'):
    clusters=collections.defaultdict(list)
    w=l=0
    for i in indices:
        a,b=data[i,treatment],data[i,other]
        d=a['solve']-b['solve']
        w+=d>0;l+=d<0
        clusters[panel[i]['Package']].append((d,a['tokens'],b['tokens']))
    def measure(groups):
        x=[v for g in groups for v in g]
        return (sum(v[0] for v in x)*100/len(x),100-100*sum(v[1] for v in x)/sum(v[2] for v in x))
    rng=random.Random(3840)
    units=list(clusters.values())
    boot=[measure(rng.choices(units,k=len(units))) for _ in range(10000)]
    def interval(j):
        v=sorted(z[j] for z in boot)
        return [round(x,2) for x in [measure(units)[j],v[249],v[9749]]]
    return dict(wtl=[w,len(indices)-w-l,l],delta_pp=interval(0),saved_pct=interval(1))


def score():
    panel=json.loads((OUT/'panel.json').read_bytes())
    rows=json.loads((OUT/'events.json').read_bytes())
    assert trial.digest(trial.encode(panel))==PANEL and len(panel)==77
    data={(r['id'],r['arm']):stats(r,panel[r['id']]) for r in rows}
    assert len(data)==len(rows)==len(panel)*3
    results={}
    for kind in ['ambiguous','simple','pooled']:
        indices=[i for i,t in enumerate(panel) if kind=='pooled' or (len(t['Hits'])<len(t['Sites']))==(kind=='ambiguous')]
        obj=results[kind]=dict(n=len(indices),packages=len({panel[i]['Package'] for i in indices}))
        for arm in trial.ARMS:
            obj[arm]={k:sum(data[i,arm][k] for i in indices) for k in data[0,arm]}
            if arm!='impact': obj['vs_'+arm]=compare(data,arm,panel,indices)
    print(json.dumps(results,indent=2))


if __name__=='__main__':
    if not __debug__: raise RuntimeError('checks required')
    if '--export' in sys.argv: export()
    score()
