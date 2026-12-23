"""Compare independent consumer states prepared by the unmodified candidate."""
import hashlib,json,os,subprocess,sys,time,tempfile,platform,resource
from pathlib import Path
from bench_pair import SUITE,digest,verify
binary=Path(sys.argv[1]).resolve()
output=Path(sys.argv[2])
root=Path(sys.argv[3]).resolve()
spec=next(r for r in json.loads((SUITE/'repos.json').read_bytes()) if r['name']=='django')
verify(root,spec['revision'])
queries=[q['query'] for q in json.loads((SUITE/'annotations/django.json').read_bytes())]
recipe={'cached':[], 'rows':['tree'], 'base':['tree','verified-rows'], 'rehash':['verified'], 'empty':None}
data=dict(spec=spec,host=platform.platform(),queries=queries,binary=digest(binary.read_bytes()),recipe=recipe,observations=[],complete=False)
with tempfile.TemporaryDirectory() as tmp:
    path=Path(tmp)
    env={k:v for k,v in os.environ.items() if not k.startswith('REPOMAP_')}
    env.update(REPOMAP_EMBED='1',RAYON_NUM_THREADS='4',REPOMAP_CACHE_DIR=str(path/'build'))
    built=json.loads(subprocess.check_output([binary,'index',root,'--json','--snapshot',path],env=env))
    assert built['model']=='potion-code-16M-v2'
    snap=Path(built['snapshot'])
    data.update(snapshot=snap.name,bytes=snap.stat().st_size,files=built['files'])
    env.update(REPOMAP_BASE=str(snap))
    def lookup(query,cache):
        local=dict(env,REPOMAP_CACHE_DIR=str(cache))
        before=resource.getrusage(resource.RUSAGE_CHILDREN)
        start=time.perf_counter()
        payload=subprocess.check_output([binary,'search',query,'-C',root,'--json'],env=local)
        ms=(time.perf_counter()-start)*1000
        after=resource.getrusage(resource.RUSAGE_CHILDREN)
        hits=json.loads(payload)['hits']
        assert hits
        return dict(ms=ms,cpu_ms=((after.ru_utime-before.ru_utime)+(after.ru_stime-before.ru_stime))*1000,answer=digest(json.dumps(hits,sort_keys=True).encode()))
    arms=list(recipe)
    for i,q in enumerate(queries):
        control=lookup(q,path/'build')
        for arm in arms[i%len(arms):]+arms[:i%len(arms)]:
            fresh=path/f'{arm}-{i}'
            if recipe[arm] is not None:
                assert lookup(q,fresh)['answer']==control['answer']
                cache,=[p for p in fresh.rglob(snap.name) if p.is_dir()]
                assert all((cache/k).is_file() for k in ('verified','tree','verified-rows'))
                for item in recipe[arm]:
                    (cache/item).unlink()
            else:
                assert not fresh.exists()
            row=lookup(q,fresh)
            assert row['answer']==control['answer']
            data['observations'].append(dict(i=i,arm=arm,control=control['answer'],**row))
            output.write_text(json.dumps(data))
verify(root,spec['revision'])
data['complete']=True
output.write_text(json.dumps(data,indent=2))
