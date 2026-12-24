"""One typed trace-argument edit plan per task and arm, fixed total schedule."""
import json
import os
from pathlib import Path
import re
import subprocess as sp
import sys
import time
import evidence
import frame

sys.path.insert(0,str(Path(__file__).resolve().parents[1]/'revise'))
import audit
import experiment as x
import sites

if not __debug__: raise RuntimeError('checks required')
RUN = x.RUN.with_name('origin')
ARMS = [*x.ARMS,'prune','matched','sites']
FRAME = '165c8215fbc39f22ca886bb656c4c776814c2cc6eb75e274f9cacc2dde80745d'
FILES = '320e7468a0dad4e8fe020d6374d523757613f93e409ba1cd56b6d31c2f123841'
PANEL = '1a2cc5b4ba8e4ea28dd1216037187cb00b534a2231ff40d165a0e2b12af6e618'


def start(work,select=frame.select,panel_sha=PANEL,source='corpus.go',mode='origin'):
    env=dict(os.environ,CGO_ENABLED='0',GOPROXY='off',GOTOOLCHAIN='local',GOENV='off',GOWORK='off',GOFLAGS='')
    sp.run(['go','build','-o',work/'grade',source],check=True,env=env)
    judges={}
    tasks={}
    for g in frame.GROUPS:
        (work/g).mkdir()
        p=judges[g]=sp.Popen([work/'grade',work/g,g,mode],stdin=sp.PIPE,stdout=sp.PIPE,env=env)
        tasks[g]=[]
        while True:
            t=json.loads(p.stdout.readline())
            if t is None: break
            tasks[g].append(t)
    panel,meta=select(tasks,work)
    assert meta['frame_sha']==FRAME and meta['files_sha']==FILES and meta['sample_sha']==panel_sha
    return judges,panel,dict(meta,model=x.MODEL)


def close(judges):
    for p in judges.values(): p.stdin.close()
    assert all(p.wait()==0 for p in judges.values())


def check(p,t,args,edits):
    p.stdin.write(x.encode(dict(Package=t['Package'],Target=t['Target'],Arguments=args,Edits=edits))+b'\n')
    p.stdin.flush()
    return json.loads(p.stdout.readline())


def public(t):
    return {k:v for k,v in t.items() if k not in ('Hits','group')}


def request(root,t,ids,i):
    assert 1<=len(ids)<=24
    def line(s):
        b=(root/s['File']).read_bytes()
        off=s['Offset']
        left=b[b.rfind(b'\n',0,off)+1:off].lstrip()[-56:]
        code=left+b[off:off+56].split(b'\n',1)[0]
        return code.decode(errors='replace')
    text=('Add a first string parameter for tracing to this Go method:\n'+line(t['Def'])+
          '\nUpdate every call to this receiver type only. Pass the enclosing function or method name '
          '(bare identifier, outer named function for closures; <module> outside functions). '
          'For each numbered call in order output this name, or - for an unrelated receiver.\n')
    for j,k in enumerate(ids,1):
        s=t['Sites'][k]
        file,number=s['Caller'].rsplit('#',1)[0].rsplit(':',1)
        head=(root/file).read_bytes().split(b'\n')[int(number)-1].strip()[:90]
        hint=evidence.context(root,t,k)
        text+=f'{j}) {file}: '+head.decode(errors='replace')+'\n'
        if hint: text+='   '+hint[:75]+'\n'
        text+=f"   L{s['Line']} {line(s)}\n"
    text+=f'Output {len(ids)} space-separated answers in order. Example format: TestOpen - parseData. No explanation.'
    grammar=('root ::= '+' " " '.join(['answer']*len(ids))+'\n'
             'answer ::= "-" | "<module>" | [A-Za-z_] [A-Za-z_0-9]*')
    return dict(model='local-coder7',messages=[dict(role='user',content=text.replace('<|','< |'))],
                temperature=0,max_tokens=256,seed=3840+i,grammar=grammar)


def decode(ids,action,finish):
    parts=action.split(' ')
    if finish!='stop' or len(parts)!=len(ids): return None,None
    if not all(re.fullmatch(r'-|<module>|[a-zA-Z_][a-zA-Z_0-9]*',p) for p in parts): return None,None
    return [p for p in parts if p!='-'],[i for i,p in zip(ids,parts) if p!='-']


def retrieve(root,t,arm,old,new):
    if arm in ('prune','matched'):
        universe=sites.project(root,t,'rg',old,new)
        limit=None
        if arm=='matched':
            limit=len(retrieve(root,t,'sites',old,new)['raw'] or universe)
        return dict(raw=evidence.menu(root,t,universe,limit))
    try:
        return dict(raw=sites.project(root,t,arm,old,new))
    except (sp.SubprocessError,ValueError,KeyError) as err:
        if arm=='rg': raise
        return dict(raw=[],error=type(err).__name__)


def episode(i,t,root,arm,old,new,judge):
    row=dict(id=i,arm=arm,events=[],**retrieve(root,t,arm,old,new))
    ids=row['raw'] or sites.project(root,t,'rg',old,new)
    req=request(root,t,ids,i)
    before=time.monotonic()
    response=x.chat(req)
    e=dict(ids=ids,request=req,response=response,ms=round(1000*(time.monotonic()-before),3))
    row['events'].append(e)
    choice,=response['choices']
    args,edits=decode(ids,choice['message']['content'],choice['finish_reason'])
    e.update(args=args,edits=edits)
    if edits is not None: e['report']=check(judge,t,args,edits)
    return row


def run(old,new):
    assert x.digest((RUN.parent/'coder7.gguf').read_bytes())==x.MODEL
    RUN.mkdir(mode=0o700)
    work=RUN/'src'
    work.mkdir()
    judges,panel,meta=start(work)
    meta.update(old=x.digest(Path(old).read_bytes()),new=x.digest(Path(new).read_bytes()))
    (RUN/'meta.json').write_bytes(x.encode(meta))
    (RUN/'panel.json').write_bytes(x.encode(panel))
    print(meta,flush=True)
    try:
        with (RUN/'raw.jsonl').open('xb') as f:
            for i,t,arm in x.schedule(panel,ARMS):
                root=work/t['group']/t['Package'].replace('/','_')
                r=episode(i,public(t),root,arm,old,new,judges[t['group']])
                f.write(x.encode(r)+b'\n');f.flush();os.fsync(f.fileno())
                print(i,arm,flush=True)
    finally:
        close(judges)


if __name__=='__main__': run(*sys.argv[1:])
