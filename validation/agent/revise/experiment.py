"""Paired typechecked client edits with one repair turn, no empty-menu arms."""
import http.client
import json
import os
from pathlib import Path
import random
import subprocess as sp
import sys
import time

sys.path.insert(0,str(Path(__file__).resolve().parents[1]/'gochange'))
from trial import ARMS, choose, project, digest, encode

RUN = Path('../.local/revise').resolve()
MODEL = '509287f78cb4d4cf6b3843734733b914b2c158e43e22a7f4bf5e963800894d3c'
PANEL = '7ea7ea6f493623588062b0695233ec967e0d2c573509b93cfde5ab9effda8e4a'
FRAME = 'ab913b1df26488d656e9687aaaf11e2a8266aa5dfb58fb1362059f910a2443fb'


def start(work,scope="scope.go",frame_sha=FRAME,panel_sha=PANEL):
    p = sp.Popen(['go','run',scope,work],stdin=sp.PIPE,stdout=sp.PIPE,
                 env=dict(os.environ,CGO_ENABLED='0',GOPROXY='off',GOTOOLCHAIN='local'))
    frame=[]
    while True:
        t=json.loads(p.stdout.readline())
        if t is None: break
        frame.append(t)
    panel=choose(frame)
    if digest(encode(frame))!=frame_sha or digest(encode(panel))!=panel_sha:
        raise ValueError('frame')
    files = {str(f.relative_to(work)):digest(f.read_bytes()) for f in sorted(work.glob('*/*.go'))}
    return p,panel,dict(frame=len(frame),frame_sha=frame_sha,sample_sha=panel_sha,
                        files_sha=digest(encode(files)),files=len(files),model=MODEL)


def check(p,t,edits):
    p.stdin.write(encode(dict(Package=t['Package'],Target=t['Target'],Edits=edits))+b'\n')
    p.stdin.flush()
    return json.loads(p.stdout.readline())


def prompt(root,t,ids,prev,issue):
    def line(s):
        b=(root/s['File']).read_bytes()
        off=s['Offset']
        start=b.rfind(b'\n',0,off)+1
        end=b.find(b'\n',off)
        fragment=b[start:off].lstrip()[-64:]+b[off:min(off+64,end if end!=-1 else len(b))]
        return fragment.decode(errors='replace')
    def loc(s): return f"{s['File']}:{s['Line']}"
    name=t['Name']
    text=(f"Go package {t['Package']}. Method {name} has been renamed {name}Updated. Original {loc(t['Def'])}: {line(t['Def'])}\n"
          'Fix all calls on this receiver type. Leave calls on other types or packages alone.\n')
    if issue is not None:
        text+=(f"Previous patch failed type checking at {issue['File']}:{issue['Line']}: {issue['Msg'][:180]}\n"
               'Reconsider the entire patch. Each line shows the previous decision and the original source.\n')
    for k,i in enumerate(ids,1):
        s=t['Sites'][i]
        old=('edited ' if i in prev else 'unchanged ') if issue else ''
        text+=f"{k}. {old}{loc(s)} in {s['Caller'].split('#')[1]}: {line(s)}\n"
    return text+f'Output exactly {len(ids)} letters in order, one for each listed call: Y to rename, N to leave unchanged. No spaces.'


def request(text,n,seed):
    return dict(model='local-coder7',messages=[dict(role='user',content=text)],temperature=0,
                max_tokens=n+2,seed=seed,grammar='root ::='+' [YN]'*n)


def chat(req):
    conn=http.client.HTTPConnection('127.0.0.1',18347,timeout=240)
    try:
        conn.request('POST','/v1/chat/completions',json.dumps(req),{'Content-Type':'application/json'})
        r=conn.getresponse()
        out=json.loads(r.read())
        if r.status!=200: raise ValueError(r.status)
        u=out['usage']
        if u['prompt_tokens']+u['completion_tokens']!=u['total_tokens']: raise ValueError('usage')
        return out
    finally:
        conn.close()


def decode(ids,action,finish):
    if len(action)!=len(ids) or set(action)-set('YN') or finish!='stop': return None
    return [i for i,c in zip(ids,action) if c=='Y']


def episode(i,t,root,arm,old,new,judge,project=project):
    result=dict(id=i,arm=arm,events=[])
    try:
        result['raw']=ids=project(root,t,arm,old,new)
    except (sp.SubprocessError,ValueError,KeyError) as err:
        result.update(raw=[],error=type(err).__name__)
        ids=[]
    if not ids: ids=project(root,t,'rg',old,new)
    prev=[]
    issue=None
    for turn in range(2):
        if turn: ids=project(root,t,'rg',old,new)
        if not ids or len(ids)>16: raise ValueError('menu')
        req=request(prompt(root,t,ids,prev,issue),len(ids),3840+2*i+turn)
        before=time.monotonic()
        response=chat(req)
        e=dict(ids=ids,request=req,response=response,ms=round(1000*(time.monotonic()-before),3))
        result['events'].append(e)
        choice=response['choices'][0]
        prev=e['edits']=decode(ids,choice['message']['content'],choice['finish_reason'])
        if prev is None: break
        issue=e['report']=check(judge,t,prev)
        if issue['Pass']: break
    return result


def schedule(panel,methods=ARMS):
    for i,t in enumerate(panel):
        arms=methods.copy()
        random.Random(i+3840).shuffle(arms)
        for arm in arms: yield i,t,arm


def main(old,new):
    if digest((RUN.parent/'coder7.gguf').read_bytes())!=MODEL: raise ValueError('model')
    RUN.mkdir(mode=0o700)
    work=RUN/'src'
    work.mkdir()
    judge,panel,meta=start(work)
    meta.update(old=digest(Path(old).read_bytes()),new=digest(Path(new).read_bytes()))
    (RUN/'meta.json').write_bytes(encode(meta))
    (RUN/'panel.json').write_bytes(encode(panel))
    print(meta,flush=True)
    try:
        with (RUN/'raw.jsonl').open('xb') as f:
            for i,t,arm in schedule(panel):
                root=work/t['Package'].replace('/','_')
                result=episode(i,{k:v for k,v in t.items() if k!='Hits'},root,arm,old,new,judge)
                f.write(encode(result)+b'\n');f.flush();os.fsync(f.fileno())
                print(i,arm,len(result['events']),flush=True)
    finally:
        judge.stdin.close()
        if judge.wait(): raise ValueError('judge')


if __name__=='__main__': main(*sys.argv[1:])
