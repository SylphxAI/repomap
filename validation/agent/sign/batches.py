"""Single-turn Go options literals and client migrations."""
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
RUN=x.RUN.with_name('sign')
ARMS=[*x.ARMS,'sites']
FRAME='f9246f0df09fff2590fc63991b31a9d2a655165b78cda6c699f7728759096009'
FILES='486e315a87b36179388811cdbd0a4e1e2221944a8344c6e5b0916372d2791504'
LETTERS='abcdefghijklmnopqrstuvwx'


def start(work):
    p=sp.Popen(['go','run','corpus.go',work],stdin=sp.PIPE,stdout=sp.PIPE,
               env=dict(os.environ,CGO_ENABLED='0',GOPROXY='off',GOTOOLCHAIN='local',GOENV='off',GOWORK='off',GOFLAGS=''))
    frame=[]
    while True:
        t=json.loads(p.stdout.readline())
        if t is None: break
        frame.append(t)
    files={str(f.relative_to(work)):x.digest(f.read_bytes()) for f in work.glob('*/*.go')}
    assert x.digest(x.encode(frame))==FRAME and x.digest(x.encode(files))==FILES
    counts={}
    panel=[]
    for t in sorted(frame,key=lambda t:x.digest(('sign:'+t['Package']+'/'+t['Target']).encode())):
        key=t['Package'],len(t['Hits'])<len(t['Sites'])
        n=counts.get(key,0)
        if n < (6 if key[1] else 1):
            counts[key]=n+1
            panel.append(t)
    assert len(panel)==122 and sum(n for (_,a),n in counts.items() if a)==87
    return p,panel,dict(frame=len(frame),frame_sha=FRAME,sample_sha=x.digest(x.encode(panel)),
                        files_sha=FILES,files=len(files),model=x.MODEL,n=len(panel))


def check(p,t,arg,edits):
    p.stdin.write(x.encode(dict(Package=t['Package'],Target=t['Target'],Argument=arg,Edits=edits))+b'\n')
    p.stdin.flush()
    return json.loads(p.stdout.readline())


def public(t):
    return {k:v for k,v in t.items() if k!='Hits'}


def request(root,t,ids,i):
    def line(s):
        b=(root/s['File']).read_bytes()
        off=s['Offset']
        left=b[b.rfind(b'\n',0,off)+1:off].lstrip()[-96:]
        code=left+b[off:off+72].split(b'\n',1)[0]
        return code.decode(errors='replace')
    prompt=('Add a first parameter to this Go method:\n'+line(t['Def'])+
            '\ntype '+t['OptionType']+' struct { Trace bool; Attempts int }\n'
            'Pass a keyed struct literal enabling tracing with three attempts. '
            'Edit all calls on this receiver type only. Proposed batch:\n')
    last=None
    for k,index in zip(LETTERS,ids):
        site=t['Sites'][index]
        if last!=site['Caller']:
            last=site['Caller']
            file,number=last.split('#')[0].rsplit(':',1)
            head=(root/file).read_bytes().split(b'\n')[int(number)-1].strip()[:96]
            prompt+=file+': '+head.decode(errors='replace')+'\n'
        prompt+=f"{k}) L{site['Line']} {line(site)}\n"
    prompt+='Output the typed Go literal, space, then ALL to apply batch or lowercase letters of matching calls only. No explanation.'
    grammar=('root ::= ident ws "{" ws field ws "," ws field ws "} " ("ALL" | ['+LETTERS[:len(ids)]+']+)\n'
             'field ::= ident ws ":" ws (ident | [0-9]+)\n'
             'ident ::= [A-Za-z_] [A-Za-z_0-9]*\n'
             'ws ::= " "*')
    return dict(model='local-coder7',messages=[dict(role='user',content=prompt.replace('<|','< |'))],
                temperature=0,max_tokens=72,seed=3840+i,grammar=grammar)


def decode(ids,action,finish):
    m=re.fullmatch(r'([A-Za-z_][A-Za-z_0-9]* *\{[A-Za-z_0-9 :,]+\}) (ALL|[a-x]+)',action)
    if finish!='stop' or not m: return None,None
    arg,chars=m.groups()
    if chars=='ALL': return arg,ids
    if set(chars)-set(LETTERS[:len(ids)]): return None,None
    return arg,[j for k,j in zip(LETTERS,ids) if k in chars]


def retrieve(root,t,arm,old,new):
    try:
        return dict(raw=sites.project(root,t,arm,old,new))
    except (sp.SubprocessError,ValueError,KeyError) as err:
        if arm=='rg': raise
        return dict(raw=[],error=type(err).__name__)


def episode(i,t,root,arm,old,new,judge):
    row=dict(id=i,arm=arm,events=[],**retrieve(root,t,arm,old,new))
    ids=row['raw'] or sites.project(root,t,'rg',old,new)
    assert 1<=len(ids)<=24
    req=request(root,t,ids,i)
    before=time.monotonic()
    response=x.chat(req)
    e=dict(ids=ids,request=req,response=response,ms=round(1000*(time.monotonic()-before),3))
    row['events'].append(e)
    choice,=response['choices']
    arg,edits=decode(ids,choice['message']['content'],choice['finish_reason'])
    e.update(arg=arg,edits=edits)
    if edits is not None: e['report']=check(judge,t,arg,edits)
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
