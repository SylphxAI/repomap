"""One follow-up arm, without replay or selection on previous decisions."""
import json
import os
from pathlib import Path
import subprocess as sp
import sys
import tempfile
import audit
import experiment as x

RUN = x.RUN.with_name('sites')
OUT = Path('lines')


def project(root,t,arm,old,new):
    if arm!='sites': return x.project(root,t,arm,old,new)
    target=t['Target']
    result=json.loads(sp.check_output([new,'impact','--oracle','--sites',target],cwd=root,
                      timeout=60,stderr=sp.PIPE,env=dict(os.environ, REPOMAP_EMBED='0')))
    if result.get('target') != target: raise ValueError('unresolved')
    lines={(s['path'],s['line']) for s in result['sites']}
    return [i for i,s in enumerate(t['Sites']) if (s['File'],s['Line']) in lines]


def run(new):
    if x.digest((RUN.parent/'coder7.gguf').read_bytes())!=x.MODEL: raise ValueError('model')
    RUN.mkdir(mode=0o700)
    work=RUN/'src'
    work.mkdir()
    judge,panel,meta=x.start(work)
    meta['sites']=x.digest(Path(new).read_bytes())
    (RUN/'meta.json').write_bytes(x.encode(meta))
    (RUN/'panel.json').write_bytes(x.encode(panel))
    print(meta,flush=True)
    try:
        with (RUN/'raw.jsonl').open('xb') as f:
            for i,t in enumerate(panel):
                root=work/t['Package'].replace('/','_')
                result=x.episode(i,{k:v for k,v in t.items() if k!='Hits'},root,'sites',None,new,judge,project)
                f.write(x.encode(result)+b'\n');f.flush();os.fsync(f.fileno())
                print(i,len(result['events']),flush=True)
    finally:
        judge.stdin.close()
        if judge.wait(): raise ValueError('judge')


def score(work=None,new=None):
    def load(d,f): return json.loads((d/(f+'.json')).read_bytes())
    panel,meta,rows=[load(OUT,f) for f in ['panel','meta','events']]
    assert panel==load(audit.OUT,'panel') and x.digest(x.encode(panel))==meta['sample_sha']==x.PANEL
    assert meta['model']==x.MODEL and meta['frame_sha']==x.FRAME
    prior=load(audit.OUT,'meta')
    for k in ('files_sha','model','sample_sha','frame_sha'): assert prior[k]==meta[k]
    data={}
    for (i,t,arm),r in zip(x.schedule(panel),load(audit.OUT,'events'),strict=True):
        assert (r['id'],r['arm'])==(i,arm) and (i,arm) not in data
        data[i,arm]=audit.audit_row(t,r,None,None,())
    judge=None
    if work:
        judge,expected,details=x.start(work)
        assert panel==expected and details.items()<=meta.items()
        if new: print('replay same binary digest:',x.digest(Path(new).read_bytes())==meta['sites'],file=sys.stderr)
    try:
        for i,(t,r) in enumerate(zip(panel,rows,strict=True)):
            assert (r['id'],r['arm'])==(i,'sites')
            data[i,'sites']=audit.audit_row(t,r,judge,work,(None,new) if new else (),project)
    finally:
        if judge:
            judge.stdin.close()
            assert judge.wait()==0
    assert len(data)==552
    results={}
    for kind in ['ambiguous','simple','pooled']:
        indices=[i for i,t in enumerate(panel) if kind=='pooled' or (len(t['Hits'])<len(t['Sites']))==(kind=='ambiguous')]
        obj=results[kind]=dict(n=len(indices),packages=len({panel[i]['Package'] for i in indices}))
        for arm in [*x.ARMS,'sites']:
            obj[arm]={k:sum(data[i,arm][k] for i in indices) for k in data[0,arm]}
            if arm!='sites': obj['vs_'+arm]=audit.compare(data,arm,panel,indices,'sites')
    print(json.dumps(results,indent=2))


if __name__=='__main__':
    if '--run' in sys.argv: run(sys.argv[2])
    else:
        if '--export' in sys.argv: audit.export(RUN,OUT)
        if '--check' in sys.argv:
            with tempfile.TemporaryDirectory() as work: score(Path(work),*sys.argv[sys.argv.index('--check')+1:])
        else: score()
