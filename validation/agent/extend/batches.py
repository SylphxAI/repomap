"""One proposed Go method migration per turn; one repair with feedback."""
import json
import os
from pathlib import Path
import re
import subprocess as sp
import sys
import time

sys.path.insert(0,str(Path(__file__).resolve().parents[1]/'revise'))
import audit
import experiment as x
import sites

if not __debug__: raise RuntimeError('checks required')
RUN=x.RUN.with_name('extend')
ARMS=[*x.ARMS,'sites']
FRAME='2386c69d0deee81ce068522e7f4ca333fccc907996975b15c2f3e429fa7a14ad'
FILES='4c6a9ba66ef3c0f6f7b28ca120c117482e1f943523cbf621d40ecbaff44ff2a3'
LETTERS='abcdefghijklmnopqrstuvwx'


def start(work):
    p=sp.Popen(['go','run','corpus.go',work],stdin=sp.PIPE,stdout=sp.PIPE,
               env=dict(os.environ,CGO_ENABLED='0',GOPROXY='off',GOTOOLCHAIN='local'))
    frame=[]
    while True:
        t=json.loads(p.stdout.readline())
        if t is None: break
        frame.append(t)
    files={str(f.relative_to(work)):x.digest(f.read_bytes()) for f in work.glob('*/*.go')}
    assert x.digest(x.encode(frame))==FRAME and x.digest(x.encode(files))==FILES
    ambiguous=[t for t in frame if len(t['Hits'])<len(t['Sites'])]
    simple=[t for t in x.choose(frame) if len(t['Hits'])==len(t['Sites'])]
    panel=sorted(ambiguous+simple,key=lambda t:x.digest(('extend:'+t['Package']+'/'+t['Target']).encode()))
    assert len(ambiguous)==118
    return p,panel,dict(frame=len(frame),frame_sha=FRAME,sample_sha=x.digest(x.encode(panel)),
                        files_sha=FILES,files=len(files),model=x.MODEL,n=len(panel))


def check(p,t,name,edits):
    p.stdin.write(x.encode(dict(Package=t['Package'],Target=t['Target'],Name=name,Edits=edits))+b'\n')
    p.stdin.flush()
    return json.loads(p.stdout.readline())


def public(t):
    return {k:v for k,v in t.items() if k not in ('Hits','Want')}


def request(root,t,ids,i,prior=None):
    def line(s):
        b=(root/s['File']).read_bytes()
        off=s['Offset']
        start=b.rfind(b'\n',0,off)+1
        text=b[start:].split(b'\n',1)[0]
        code=text[:off-start].lstrip()[-96:]+text[off-start:off-start+72]
        return f"{s['File']}:{s['Line']} "+code.decode(errors='replace')
    prompt=('Rename this Go method by appending its receiver type name (uppercase first character, omit * and type arguments). '
            'Example: func (s *store[T]) Put() becomes PutStore.\n'+line(t['Def'])+'\n'
            'Update all calls on that type, not other types. Proposed batch:\n')
    for key,index in zip(LETTERS,ids):
        site=t['Sites'][index]
        prompt+=f"{key}) {site['Caller'].split('#')[1]}: {line(site)}\n"
    if prior:
        name,edits,report=prior
        prompt+=(f"Previous patch {name} on calls "+''.join(k for k,j in zip(LETTERS,ids) if j in edits)+
                 f" failed at {report['File']}:{report['Line']} {report['Msg'][:160]}\nReconsider the whole batch.\n")
    prompt+='Output new method name, space, then ALL to apply batch or lowercase letters of matching calls only. No explanation.'
    grammar=('root ::= [A-Za-z_] [a-zA-Z0-9_]* " " ("ALL" | ['+LETTERS[:len(ids)]+']+)')
    return dict(model='local-coder7',messages=[dict(role='user',content=prompt.replace('<|','< |'))],
                temperature=0,max_tokens=48,seed=3840+2*i+int(prior is not None),grammar=grammar)


def decode(ids,action,finish):
    m=re.fullmatch(r'([A-Za-z_][A-Za-z0-9_]*) (ALL|[a-x]+)',action)
    if finish!='stop' or not m: return None,None
    name,chars=m.groups()
    if chars=='ALL': return name,ids
    if set(chars)-set(LETTERS[:len(ids)]): return None,None
    return name,[j for k,j in zip(LETTERS,ids) if k in chars]


def retrieve(root,t,arm,old,new):
    try:
        return dict(raw=sites.project(root,t,arm,old,new))
    except (sp.SubprocessError,ValueError,KeyError) as err:
        if arm=='rg': raise
        return dict(raw=[],error=type(err).__name__)


def episode(i,t,root,arm,old,new,judge):
    row=dict(id=i,arm=arm,events=[],**retrieve(root,t,arm,old,new))
    prior=None
    for turn in range(2):
        ids=row['raw'] if turn==0 and row['raw'] else sites.project(root,t,'rg',old,new)
        assert 1<=len(ids)<=24
        req=request(root,t,ids,i,prior)
        before=time.monotonic()
        response=x.chat(req)
        e=dict(ids=ids,request=req,response=response,ms=round(1000*(time.monotonic()-before),3))
        row['events'].append(e)
        choice,=response['choices']
        name,edits=decode(ids,choice['message']['content'],choice['finish_reason'])
        e.update(name=name,edits=edits)
        if edits is None: break
        report=e['report']=check(judge,t,name,edits)
        if report['Pass']: break
        prior=(name,edits,report)
    return row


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
                r=episode(i,public(t),root,arm,old,new,judge)
                f.write(x.encode(r)+b'\n');f.flush();os.fsync(f.fileno())
                print(i,arm,len(r['events']),flush=True)
    finally:
        judge.stdin.close()
        assert judge.wait()==0


if __name__=='__main__': run(*sys.argv[1:])
