"""Frozen agent menu, actions and judge. Never run or import code from the sample."""
import ast
import http.client
import json
import os
from pathlib import Path
import random
import subprocess as sp
import sys
import time

from frame import ART, describe, digest, encode, library, sample, signature, bind, site

RUN = ART/'binding'
SAMPLE = '5aa50f28911a1aeb57967dceddbc9f4c96d6f063306180e2f4d8f10d0b2c9e58'
GGUF = 'cc324af070c2ecbfd324a30884d2f951a7ff756aba85cb811a6ec436933bb046'
ARMS = ['rg','old','new']


def repo(root, files):
    root.mkdir()
    for p,s in files.items():
        (root/p).parent.mkdir(parents=True,exist_ok=True)
        (root/p).write_bytes(s.encode())
    for cmd in [['init','-q'],['add','-f','.'],['commit','-qm','base']]:
        sp.run(['git','-c','user.name=Kyle Tse','-c','user.email=hi@kylet.se',*cmd],cwd=root,check=True)


def lookup(t,sites,arm,env):
    root = RUN/'src'
    def rg():
        b=sp.check_output(['rg','--no-config','--hidden','--no-ignore','-g','*.py','-F','-l','--',t['name'],'.'],cwd=root,timeout=60)
        paths={s.removeprefix('./') for s in b.decode().splitlines()}
        return [i for i,(p,c) in enumerate(sites) if p in paths]
    if arm=='rg':return 'literal',rg(),None
    r=sp.run([env[arm],'impact','--changed','--json','--depth','1','--include-fixtures'],cwd=root,
             env=dict(os.environ,REPOMAP_EMBED='0',RAYON_NUM_THREADS='6'),capture_output=True,timeout=60)
    if r.returncode not in (0,1) or not r.stdout:
        return 'error_literal',rg(),None
    result=json.loads(r.stdout)
    diags=result['verification']['diagnostics']
    ids=[i for i,(p,c) in enumerate(sites) if any(d['file']==p and d['line']==c.func.lineno
         and (d.get('column') or c.func.col_offset+1)==c.func.col_offset+1
         and d['kind'] in ('arity','binding') for d in diags)]
    if ids:return 'diagnostics',ids,result
    ids=[i for i,(p,c) in enumerate(sites) if p in result['files']]
    if ids:return 'files',ids,result
    return 'empty_literal',rg(),result


def ask(t,sites,i,seed):
    p,c=sites[i]
    n=t['keep']; names=t['names']
    before=t['name']+'('+', '.join(names)+')'
    after=t['name']+'('+', '.join(names[:n]+['*']+names[n:])+')'
    text=(f"Python API in {t['file']}: {before} became {after} (parameter order shown; defaults omitted).\n"
          f"Candidate client {p}:{c.lineno}: {ast.unparse(c)[:280]}\n"
          f"If unrelated or already invalid before, return SKIP. Otherwise rewrite the last {len(c.args)-n} positional arguments as keywords. "
          "Return only the new keyword names in order, comma-separated without spaces.")
    req=dict(model='local-coder',messages=[dict(role='user',content=text)],temperature=0,max_tokens=40,seed=seed,
             grammar='root ::= "SKIP" | name ("," name)*\nname ::= [A-Za-z_] [a-zA-Z_0-9]*')
    conn=http.client.HTTPConnection('127.0.0.1',18340,timeout=180)
    start=time.monotonic()
    try:
        conn.request('POST','/v1/chat/completions',json.dumps(req),{'Content-Type':'application/json'})
        response=conn.getresponse()
        if response.status!=200:raise ValueError(response.status)
        raw=json.loads(response.read())
        usage=raw['usage']
        if usage['prompt_tokens']+usage['completion_tokens']!=usage['total_tokens']:raise ValueError('usage')
        return dict(id=i,request=req,response=raw,ms=round(1000*(time.monotonic()-start),3))
    finally:conn.close()


def action(e):
    choice=e['response']['choices'][0]
    if choice['finish_reason']!='stop':return None
    a=choice['message']['content']
    return [] if a=='SKIP' else a.split(',')


def judge(t,sites,files,edits):
    # Compare original bindings with bindings of the edited AST, by position
    # markers rather than by value (two equal expressions are not interchangeable).
    gold={tuple(site(f,c)) for f,c in t['gold']}
    locs={tuple(site(*sites[i])):v for i,v in edits.items()}
    if any(v is None for v in locs.values()):return 'invalid'
    if {k for k,v in locs.items() if v}!=gold:return 'locations'
    d=t['definition'];n=t['keep']
    before=signature(d,len(d.args.posonlyargs+d.args.args))
    after=signature(d,n)
    for f in sorted({p for p,c in t['gold']}):
        tree=ast.parse(files[f]); found=0
        for c in ast.walk(tree):
            if not isinstance(c,ast.Call):continue
            if getattr(c.func,"id",getattr(c.func,"attr",None))!=d.name:continue
            k=tuple(site(f,c))
            if k not in gold:continue
            found+=1;names=locs[k]
            expected=bind(before,c)
            if expected is None or bind(after,c) is not None:raise ValueError('oracle')
            if len(names)!=len(c.args)-n or len(set(names))!=len(names):return 'arguments'
            kwargs={a.arg:'kw:'+a.arg for a in c.keywords}
            if set(names)&kwargs.keys():return 'duplicate'
            kwargs.update(zip(names,range(n,len(c.args))))
            try:actual=after.bind(*range(n),**kwargs).arguments
            except TypeError:return 'binding'
            if actual!=expected:return 'values'
            c.keywords[:0]=[ast.copy_location(ast.keyword(arg=name,value=v),v) for name,v in zip(names,c.args[n:])]
            del c.args[n:]
        if found!=sum(p==f for p,c in t['gold']):raise ValueError('AST positions')
        try:compile(tree,f,'exec')
        except (ValueError,SyntaxError):return 'compile'
    return 'pass'


def main(old,new):
    if digest((ART/'coder15.gguf').read_bytes())!=GGUF:raise ValueError('model')
    files,defs,calls=library();panel=sample(files,defs,calls)
    h=digest(encode(list(map(describe,panel))))
    if h!=SAMPLE:raise ValueError(h)
    # Positive and negative controls before exposing the arms.
    for t in panel:
        sites=[(p,c) for p,c,refs in t['sites']]
        names=describe(t)['names']
        good={i:names[t['keep']:len(c.args)] for i,(p,c) in enumerate(sites) if (p,c) in t['gold']}
        if judge(t,sites,files,good)!='pass' or judge(t,sites,files,{})=='pass':raise ValueError('controls')
    RUN.mkdir(mode=0o700)
    meta=dict(files_sha=digest(encode(files)),files=len(files),sample_sha=h,model=GGUF,
              old=digest(Path(old).read_bytes()),new=digest(Path(new).read_bytes()))
    (RUN/'meta.json').write_bytes(encode(meta))
    root=RUN/'src';repo(root,files)
    with (RUN/'raw.jsonl').open('xb') as f:
        for i,t in enumerate(panel):
            p=root/t['file'];p.write_bytes(t['edited'].encode())
            sites=[(file,c) for file,c,refs in t['sites']]
            # No labels, binding oracle, imports, or classifier passed into the client.
            task={k:v for k,v in describe(t).items() if k not in ('gold','sites')}
            arms=ARMS.copy();random.Random(i+3840).shuffle(arms)
            for arm in arms:
                start=time.monotonic()
                source,ids,result=lookup(task,sites,arm,dict(old=old,new=new))
                elapsed=round(1000*(time.monotonic()-start),3)
                if not ids:raise ValueError('empty')
                events=[ask(task,sites,j,3840+i*20+j) for j in ids]
                outcome=judge(t,sites,files,{e['id']:action(e) for e in events})
                f.write(encode(dict(task=i,arm=arm,source=source,lookup_ms=elapsed,tool=result,
                                    events=events,outcome=outcome))+b'\n');f.flush();os.fsync(f.fileno())
                print(i,arm,len(ids),flush=True)
            p.write_bytes(files[t['file']].encode())


if __name__=='__main__':main(*sys.argv[1:])
