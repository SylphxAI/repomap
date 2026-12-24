"""Check every choice and tool. Reconstruct optional type and retrieval witnesses."""
if not __debug__: raise RuntimeError('checks required')
import json
from pathlib import Path
import sys
import tempfile

import experiment as x
from analyze import compare

OUT=Path('receipts')


def export(src=x.RUN,out=OUT):
    panel=json.loads((src/'panel.json').read_bytes())
    meta=json.loads((src/'meta.json').read_bytes())
    raw=(src/'raw.jsonl').read_bytes()
    meta['raw_sha']=x.digest(raw)
    rows=list(map(json.loads,raw.splitlines()))
    for r in rows:
        for e in r['events']:
            request=e.pop('request')
            response=e.pop('response')
            c,=response['choices']
            e.update(prompt_sha=x.digest(request['messages'][0]['content'].encode()),
                     request_sha=x.digest(x.encode(request)),usage=response['usage'],
                     finish=c['finish_reason'],action=c['message']['content'])
            if 'report' in e:
                report=e.pop('report')
                e.update(passed=report['Pass'],report_sha=x.digest(x.encode(report)))
    out.mkdir(exist_ok=True)
    for file,obj in [('meta',meta),('panel',panel),('events',rows)]:
        (out/f'{file}.json').write_bytes(x.encode(obj)+b'\n')


def audit_row(t,r,judge,work,bins,project=x.project):
    i=r['id']
    universe=list(range(len(t['Sites'])))
    assert sorted(set(r['raw']))==r['raw'] and set(r['raw'])<=set(universe)
    if r['arm']=='rg': assert r['raw']==universe
    if 'error' in r: assert not r['raw']
    if work:
        root=work/t['Package'].replace('/','_')
        if bins:
            try:
                raw=project(root,{k:v for k,v in t.items() if k!='Hits'},r['arm'],*bins)
            except (x.sp.SubprocessError,ValueError,KeyError) as err:
                assert r['error']==type(err).__name__
            else:
                assert raw==r['raw'] and 'error' not in r
    events=r['events']
    first,last=events[0],events[-1]
    assert len(events)==1+int(first.get('passed') is False)
    prev=[]
    issue=None
    for j,e in enumerate(events):
        ids=e['ids']
        assert ids==(universe if j else (r['raw'] or universe))
        u=e['usage']
        assert u['total_tokens']==u['prompt_tokens']+u['completion_tokens'] and u['prompt_tokens']>0
        assert e['edits']==x.decode(ids,e['action'],e['finish'])
        assert ('passed' in e)==(e['edits'] is not None)
        if judge:
            text=x.prompt(root,t,ids,prev,issue)
            req=x.request(text,len(ids),3840+2*i+j)
            assert x.digest(text.encode())==e['prompt_sha']
            assert x.digest(x.encode(req))==e['request_sha']
            prev=e['edits']
            if prev is not None:
                issue=x.check(judge,t,prev)
                assert issue['Pass']==e['passed'] and x.digest(x.encode(issue))==e['report_sha']
    def solved(e): return e.get('passed',False) and e['edits']==t['Hits']
    return dict(solve=solved(last),first=solved(first),invalid=last['edits'] is None,
                visible=set(first['ids'])>=set(t['Hits']),auto=first['ids']==t['Hits'],
                error='error' in r,fallback=not r['raw'],calls=len(events),
                y=sum(e['action'].count('Y') for e in events),n=sum(e['action'].count('N') for e in events),
                mixed=sum(set(e['action'])==set('YN') for e in events),
                changed=first['edits']!=last['edits'],prompt=sum(e['usage']['prompt_tokens'] for e in events),
                output=sum(e['usage']['completion_tokens'] for e in events),
                tokens=sum(e['usage']['total_tokens'] for e in events))


def audit(work=None,bins=()):
    def load(f): return json.loads((OUT/(f+'.json')).read_bytes())
    panel,meta,rows=map(load,['panel','meta','events'])
    assert x.digest(x.encode(panel))==meta['sample_sha']==x.PANEL
    assert meta['model']==x.MODEL and meta['frame_sha']==x.FRAME
    judge=None
    if work:
        judge,expected,details=x.start(work)
        assert panel==expected and details.items()<=meta.items()
        if bins:
            assert len(bins)==2
            print('replay same binary digests:',[x.digest(Path(f).read_bytes())==meta[k]
                                                for f,k in zip(bins,['old','new'])],file=sys.stderr)
    data={}
    try:
        for (i,t,arm),r in zip(x.schedule(panel),rows,strict=True):
            assert (r['id'],r['arm'])==(i,arm) and (i,arm) not in data
            data[i,arm]=audit_row(t,r,judge,work,bins)
    finally:
        if judge:
            judge.stdin.close()
            assert judge.wait()==0
    assert len(data)==414
    results={}
    for kind in ['ambiguous','simple','pooled']:
        indices=[i for i,t in enumerate(panel) if kind=='pooled' or (len(t['Hits'])<len(t['Sites']))==(kind=='ambiguous')]
        obj=results[kind]=dict(n=len(indices),packages=len({panel[i]['Package'] for i in indices}))
        for arm in x.ARMS:
            obj[arm]={k:sum(data[i,arm][k] for i in indices) for k in data[0,arm]}
            if arm!='impact': obj['vs_'+arm]=compare(data,arm,panel,indices)
    print(json.dumps(results,indent=2))


if __name__=='__main__':
    if '--export' in sys.argv: export()
    if '--check' in sys.argv:
        with tempfile.TemporaryDirectory() as work: audit(Path(work),sys.argv[sys.argv.index('--check')+1:])
    else: audit()
