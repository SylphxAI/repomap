"""One fixed-size batch per turn. No project code or generated text executed."""
import ast
import hashlib
import http.client
import json
import os
from pathlib import Path
import random
import sys
import time

from panel import RUN, controls, f, tools

MODEL='509287f78cb4d4cf6b3843734733b914b2c158e43e22a7f4bf5e963800894d3c'
SAMPLE='b3258188834da66f7cc38b29dc7046625b15a965a698e4c0f3a8d808f9ae4259'
BATCH=8


def request(task,sites,ids,i):
    n=task['keep'];names=task['names']
    after=', '.join(names[:n]+['*']+names[n:])
    def evidence(j):
        p,c=sites[j]
        code=ast.unparse(c).encode('ascii','backslashreplace').decode()[:200]
        return f'{p}:{c.lineno} ({len(c.args)} positional) {code}'
    text=(f"Python API {task['file']}: {task['name']}({after}). Defaults omitted. Only the * is new.\n"
          'Migrate callers of this function: convert affected positional arguments to keywords. '
          'Skip unrelated functions and calls invalid even under the old signature.\n'
          'First give the name of the parameter immediately AFTER the * in the new signature. '
          'Then a space, then exactly one letter per candidate in order: Y for migrate, N for skip.\n'
          +'\n'.join(evidence(j) for j in ids))
    grammar='root ::= name " "'+' [YN]'*len(ids)+'\nname ::= [A-Za-z_] [a-zA-Z_0-9]*'
    if len(text)>3700:raise ValueError('context')
    return dict(model='local-coder7',messages=[dict(role='user',content=text.replace('<|','< |'))],
                grammar=grammar,seed=3840+i,temperature=0,max_tokens=48)


def batches(ids):
    return [ids[k:k+BATCH] for k in range(0,len(ids),BATCH)]


def actions(task,sites,ids,response):
    choice,=response['choices']
    parts=choice['message']['content'].split(' ')
    names=task['names']
    if (choice['finish_reason']!='stop' or len(parts)!=2 or len(parts[1])!=len(ids)
            or set(parts[1])-set('YN') or parts[0] not in names):
        return {j:None for j in ids}
    k=names.index(parts[0])
    # Use model-selected starting keyword, positional count affected from syntax.
    return {j:names[k:k+len(sites[j][1].args)-task['keep']] if mark=='Y' else []
            for j,mark in zip(ids,parts[1])}


def ask(task,sites,ids,i):
    req=request(task,sites,ids,i)
    conn=http.client.HTTPConnection('127.0.0.1',18347,timeout=240)
    start=time.monotonic()
    try:
        conn.request('POST','/v1/chat/completions',json.dumps(req),{'Content-Type':'application/json'})
        response=conn.getresponse()
        if response.status!=200:raise ValueError(response.status)
        raw=json.loads(response.read())
        usage=raw['usage']
        if usage['prompt_tokens']+usage['completion_tokens']!=usage['total_tokens']:raise ValueError('usage')
        return dict(ids=ids,request=req,response=raw,ms=round(1000*(time.monotonic()-start),3))
    finally:conn.close()


def project(t):
    return ({k:v for k,v in f.describe(t).items() if k not in ('gold','sites')},
            [(p,c) for p,c,_ in t['sites']])


def schedule(files,panel,env):
    root=tools.RUN/'src'
    tools.repo(root,files)
    for i,t in enumerate(panel):
        task,sites=project(t)
        p=root/task['file'];p.write_bytes(t['edited'].encode())
        arms=tools.ARMS.copy();random.Random(i+3840).shuffle(arms)
        for arm in arms:
            start=time.monotonic()
            source,ids,result=tools.lookup(task,sites,arm,env)
            elapsed=round(1000*(time.monotonic()-start),3)
            if not ids:raise ValueError('empty')
            yield dict(task=i,arm=arm,source=source,lookup_ms=elapsed,tool=result,ids=ids)
        p.write_bytes(files[t['file']].encode())


def main(old,new):
    with (f.ART/'coder7.gguf').open('rb') as g:
        if hashlib.file_digest(g,'sha256').hexdigest()!=MODEL:raise ValueError('model')
    files,panel,h=controls()
    if h!=SAMPLE:raise ValueError(h)
    RUN.mkdir(mode=0o700)
    meta=dict(files_sha=f.digest(f.encode(files)),files=len(files),sample_sha=h,model=MODEL,
              old=f.digest(Path(old).read_bytes()),new=f.digest(Path(new).read_bytes()))
    (RUN/'meta.json').write_bytes(f.encode(meta))
    with (RUN/'raw.jsonl').open('xb') as out:
        for row in schedule(files,panel,dict(old=old,new=new)):
            i=row['task'];t=panel[i];task,sites=project(t)
            events=[ask(task,sites,ids,i) for ids in batches(row['ids'])]
            edits={j:a for e in events for j,a in actions(task,sites,e['ids'],e['response']).items()}
            row.update(events=events,outcome=tools.judge(t,sites,files,edits))
            out.write(f.encode(row)+b'\n');out.flush();os.fsync(out.fileno())
            print(i,row['arm'],len(events),flush=True)


if __name__=='__main__':main(*sys.argv[1:])
