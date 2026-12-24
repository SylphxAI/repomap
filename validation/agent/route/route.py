"""CPU experiment: issue-specific logging tag plus caller migration."""
import json
import os
from pathlib import Path
import re
import sys
import time
import sample
import origin as b
from origin import x, frame, evidence, sites, audit, ARMS, retrieve, public, close, FRAME, FILES

PANEL='eebb3d858cecad3cbc52db258f554928eb1f129f93cf83b0f7ab24a38cc3feab'
RUN=b.RUN.with_name('route')


def start(work):
    return b.start(work,select=sample.select,panel_sha=PANEL,source='../origin/corpus.go',mode='route')


def check(p,t,args,edits):
    return b.check(p,t,args,edits)


def request(root,t,ids,i):
    message,_=sample.stimulus(t)
    text=(f'Add a first string parameter for logging to this Go method. Pass a tag for {message}.\n'
          'Edit all calls on this receiver type only.\n')
    def line(s):
        buf=(root/s['File']).read_bytes()
        off=s['Offset']
        left=buf[buf.rfind(b'\n',0,off)+1:off].lstrip()[-56:]
        return (left+buf[off:off+56].split(b'\n',1)[0]).decode(errors='replace')
    assert 1<=len(ids)<=24
    text+=line(t['Def'])+'\n'
    for j,k in enumerate(ids,1):
        s=t['Sites'][k]
        file,number=s['Caller'].rsplit('#',1)[0].rsplit(':',1)
        head=(root/file).read_bytes().split(b'\n')[int(number)-1].strip()[:90]
        hint=evidence.context(root,t,k)
        text+=f'{j}) {file}: '+head.decode(errors='replace')+'\n'
        if hint: text+='   '+hint[:75]+'\n'
        text+=f"   L{s['Line']} {line(s)}\n"
    text+=('Output LEVEL:topic (DEBUG/INFO/WARN/ERROR and net/fs/db/ui), a space, '
           f'then {len(ids)} letters in order: Y to edit, N to skip. No explanation.')
    grammar=('root ::= ("DEBUG" | "INFO" | "WARN" | "ERROR") ":" ("net" | "fs" | "db" | "ui") " "'+' [YN]'*len(ids))
    return dict(model='local-coder7',messages=[dict(role='user',content=text.replace('<|','< |'))],
                temperature=0,max_tokens=48,seed=3840+i,grammar=grammar)


def decode(ids,action,finish):
    tag,_,mask=action.partition(' ')
    if not re.fullmatch('(DEBUG|INFO|WARN|ERROR):(net|fs|db|ui)',tag): return None,None
    edits=x.decode(ids,mask,finish)
    if edits is None: return None,None
    return [tag]*len(edits),edits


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
