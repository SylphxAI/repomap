"""Audit the full paired schedule, menus, usage and typed response witnesses."""
import json
from pathlib import Path
import sys
import tempfile

import route as b
from route import x, audit, frame

PANEL=b.PANEL
OUT=audit.OUT


def audit_row(t,r,judge,work,bins):
    universe=list(range(len(t['Sites'])))
    assert sorted(set(r['raw']))==r['raw'] and set(r['raw'])<=set(universe)
    if r['arm']=='rg': assert r['raw']==universe
    if 'error' in r: assert not r['raw']
    if work:
        root=work/t['group']/t['Package'].replace('/','_')
        if bins:
            assert b.retrieve(root,b.public(t),r['arm'],*bins)=={k:r[k] for k in ('raw','error') if k in r}
    e,=r['events']
    ids=e['ids']
    assert ids==(r['raw'] or universe)
    u=e['usage']
    assert u['total_tokens']==u['prompt_tokens']+u['completion_tokens'] and u['prompt_tokens']>0 and u['completion_tokens']>=0
    args,edits=b.decode(ids,e['action'],e['finish'])
    assert (args,edits)==(e['args'],e['edits'])
    assert ('passed' in e)==('report_sha' in e)==(edits is not None)
    if judge:
        req=b.request(root,b.public(t),ids,r['id'])
        assert x.digest(req['messages'][0]['content'].encode())==e['prompt_sha']
        assert x.digest(x.encode(req))==e['request_sha']
        if edits is not None:
            report=b.check(judge[t['group']],t,args,edits)
            assert report['Pass']==e['passed'] and x.digest(x.encode(report))==e['report_sha']
    solved=e.get('passed',False)
    want=[b.sample.stimulus(t)[1]]*len(t['Hits'])
    compiled=solved
    assert compiled==(edits==t["Hits"])
    tag=e["action"].split(" ")[0]==want[0] and edits is not None
    solved=compiled and tag
    assert solved==(edits==t['Hits'] and args==want)
    return dict(solve=solved,tag=tag,invalid=edits is None,visible=set(ids)>=set(t['Hits']),auto=ids==t['Hits'],
                length=len(ids),
                exact_edits=edits==t['Hits'],error='error' in r,fallback=not r['raw'],calls=1,
                prompt=u['prompt_tokens'],output=u['completion_tokens'],tokens=u['total_tokens'])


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
            b.close(judge)
    assert len(data)==828
    assert all(data[i,'sites']['length']==data[i,'matched']['length'] for i in range(len(panel)))
    results={}
    for kind in ['high','moderate','simple','pooled']:
        indices=[i for i,t in enumerate(panel) if kind=='pooled' or frame.kind(t)==kind]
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
