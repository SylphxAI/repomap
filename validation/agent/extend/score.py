"""Audit the full paired schedule, menus, usage and typed response witnesses."""
import json
from pathlib import Path
import sys
import tempfile

import batches as b
from batches import x, audit

PANEL='23f69d0d54d3d9704ba82340c90ac26c4d80b4752346c8b800d1661d3338a0ae'
OUT=audit.OUT


def audit_row(t,r,judge,work,bins):
    universe=list(range(len(t['Sites'])))
    assert sorted(set(r['raw']))==r['raw'] and set(r['raw'])<=set(universe)
    if r['arm']=='rg': assert r['raw']==universe
    if 'error' in r: assert not r['raw']
    if work:
        root=work/t['Package'].replace('/','_')
        if bins:
            assert b.retrieve(root,b.public(t),r['arm'],*bins)=={k:r[k] for k in ('raw','error') if k in r}
    events=r['events']
    first,last=events[0],events[-1]
    assert len(events)==1+int(first.get('passed') is False)
    prior=None
    for j,e in enumerate(events):
        ids=e['ids']
        assert ids==(universe if j else (r['raw'] or universe))
        u=e['usage']
        assert u['total_tokens']==u['prompt_tokens']+u['completion_tokens'] and u['prompt_tokens']>0 and u['completion_tokens']>=0
        name,edits=b.decode(ids,e['action'],e['finish'])
        assert (name,edits)==(e['name'],e['edits'])
        assert ('passed' in e)==('report_sha' in e)==(edits is not None)
        if e.get('passed'): assert name==t['Want']
        if judge:
            req=b.request(root,b.public(t),ids,r['id'],prior)
            assert x.digest(req['messages'][0]['content'].encode())==e['prompt_sha']
            assert x.digest(x.encode(req))==e['request_sha']
            if edits is not None:
                report=b.check(judge,t,name,edits)
                assert report['Pass']==e['passed'] and x.digest(x.encode(report))==e['report_sha']
                prior=(name,edits,report)
    def solved(e): return e.get('passed',False) and e['name']==t['Want'] and e['edits']==t['Hits']
    def all_batch(e): return e['edits'] is not None and e['action'].endswith(' ALL')
    return dict(solve=solved(last),first=solved(first),invalid=last['edits'] is None,
                visible=set(first['ids'])>=set(t['Hits']),auto=first['ids']==t['Hits'],
                first_name=first['name']==t['Want'],name=last['name']==t['Want'],
                first_all=all_batch(first),all_batches=sum(map(all_batch,events)),
                exact_edits=last['edits']==t['Hits'],error='error' in r,fallback=not r['raw'],calls=len(events),
                prompt=sum(e['usage']['prompt_tokens'] for e in events),
                output=sum(e['usage']['completion_tokens'] for e in events),
                tokens=sum(e['usage']['total_tokens'] for e in events))


def score(work=None,bins=()):
    def load(f): return json.loads((OUT/(f+'.json')).read_bytes())
    panel,meta,rows=map(load,['panel','meta','events'])
    assert x.digest(x.encode(panel))==meta['sample_sha']==PANEL
    assert meta['model']==x.MODEL and meta['frame_sha']==b.FRAME and meta['files_sha']==b.FILES
    judge=None
    if work:
        judge,expected,details=b.start(work)
        assert panel==expected and details.items()<=meta.items()
        if bins:
            assert len(bins)==2
            print('replay same binary digests:',[x.digest(Path(f).read_bytes())==meta[k]
                                                for f,k in zip(bins,['old','new'])],file=sys.stderr)
    data={}
    try:
        for (i,t,arm),r in zip(x.schedule(panel,b.ARMS),rows,strict=True):
            assert (r['id'],r['arm'])==(i,arm) and (i,arm) not in data
            data[i,arm]=audit_row(t,r,judge,work,bins)
    finally:
        if judge:
            judge.stdin.close()
            assert judge.wait()==0
    assert len(data)==564
    results={}
    for kind in ['ambiguous','simple','pooled']:
        indices=[i for i,t in enumerate(panel) if kind=='pooled' or (len(t['Hits'])<len(t['Sites']))==(kind=='ambiguous')]
        obj=results[kind]=dict(n=len(indices),packages=len({panel[i]['Package'] for i in indices}))
        for arm in b.ARMS:
            obj[arm]={k:sum(data[i,arm][k] for i in indices) for k in data[0,arm]}
            if arm!='sites': obj['vs_'+arm]=audit.compare(data,arm,panel,indices,'sites')
    print(json.dumps(results,indent=2))


if __name__=='__main__':
    if '--export' in sys.argv: audit.export(b.RUN,OUT)
    if '--check' in sys.argv:
        with tempfile.TemporaryDirectory() as work: score(Path(work),sys.argv[sys.argv.index('--check')+1:])
    else: score()
