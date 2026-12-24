"""Prospective replication on disjoint packages, four interleaved arms."""
import json
import os
from pathlib import Path
import sys
import tempfile

sys.path.insert(0,str(Path(__file__).resolve().parents[1]/'revise'))
import audit
import experiment as x
import sites

if not __debug__: raise RuntimeError('checks required')
RUN = x.RUN.with_name('residual')
OUT = audit.OUT
ARMS = [*x.ARMS,'sites']
FRAME = 'a00ea8c8be8f15863e42b7d0d2163fffa5b401c72093bc78c0f3327be9b7879d'
PANEL = 'b75a7ed3a8f860f6c0ba0b32d41e028b9b5b7729585fd650a6e2faefc84195be'


def start(work):
    return x.start(work,'../revise/scope.go',FRAME,PANEL)


def run(old,new):
    assert x.digest((RUN.parent/'coder7.gguf').read_bytes())==x.MODEL
    RUN.mkdir(mode=0o700)
    work=RUN/'src'
    work.mkdir()
    judge,panel,meta=start(work)
    meta.update(old=x.digest(Path(old).read_bytes()),new=x.digest(Path(new).read_bytes()))
    (RUN/'meta.json').write_bytes(x.encode(meta))
    (RUN/'panel.json').write_bytes(x.encode(panel))
    print(meta,flush=True)
    try:
        with (RUN/'raw.jsonl').open('xb') as f:
            for i,t,arm in x.schedule(panel,ARMS):
                root=work/t['Package'].replace('/','_')
                r=x.episode(i,{k:v for k,v in t.items() if k!='Hits'},root,arm,old,new,judge,sites.project)
                f.write(x.encode(r)+b'\n');f.flush();os.fsync(f.fileno())
                print(i,arm,len(r['events']),flush=True)
    finally:
        judge.stdin.close()
        assert judge.wait()==0


def score(work=None,bins=()):
    def load(f): return json.loads((OUT/(f+'.json')).read_bytes())
    panel,meta,rows=map(load,['panel','meta','events'])
    assert x.digest(x.encode(panel))==meta['sample_sha']==PANEL
    assert meta['model']==x.MODEL and meta['frame_sha']==FRAME
    assert not {t['Package'] for t in panel}.intersection(
        name for d in ['revise','gochange'] for name in (Path('..')/d/'packages.txt').read_text().split())
    judge=None
    if work:
        judge,expected,details=start(work)
        assert panel==expected and details.items()<=meta.items()
        if bins:
            assert len(bins)==2
            print('replay same binary digests:',[x.digest(Path(f).read_bytes())==meta[k]
                                                for f,k in zip(bins,['old','new'])],file=sys.stderr)
    data={}
    try:
        for (i,t,arm),r in zip(x.schedule(panel,ARMS),rows,strict=True):
            assert (r['id'],r['arm'])==(i,arm) and (i,arm) not in data
            data[i,arm]=audit.audit_row(t,r,judge,work,bins,sites.project)
    finally:
        if judge:
            judge.stdin.close()
            assert judge.wait()==0
    assert len(data)==532
    results={}
    for kind in ['ambiguous','simple','pooled']:
        indices=[i for i,t in enumerate(panel) if kind=='pooled' or (len(t['Hits'])<len(t['Sites']))==(kind=='ambiguous')]
        obj=results[kind]=dict(n=len(indices),packages=len({panel[i]['Package'] for i in indices}))
        for arm in ARMS:
            obj[arm]={k:sum(data[i,arm][k] for i in indices) for k in data[0,arm]}
            if arm!='sites': obj['vs_'+arm]=audit.compare(data,arm,panel,indices,'sites')
    print(json.dumps(results,indent=2))


if __name__=='__main__':
    if '--run' in sys.argv: run(*sys.argv[2:])
    else:
        if '--export' in sys.argv: audit.export(RUN,OUT)
        if '--check' in sys.argv:
            with tempfile.TemporaryDirectory() as work: score(Path(work),sys.argv[sys.argv.index('--check')+1:])
        else: score()
