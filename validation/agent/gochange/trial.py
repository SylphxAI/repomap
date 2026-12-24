"""Constrained agent client: read pre-change evidence, edit, retry once on type error."""
import collections
import hashlib
import http.client
import json
import os
from pathlib import Path
import random
import string
import subprocess as sp
import sys
import time

ART = Path('../.local').resolve()
RUN = ART/'gochange'
ARMS = ['rg','trace','impact']
LABELS = string.ascii_lowercase[:16]
GGUF = 'cc324af070c2ecbfd324a30884d2f951a7ff756aba85cb811a6ec436933bb046'


def digest(x):
    return hashlib.sha256(x).hexdigest()


def encode(x):
    return json.dumps(x, sort_keys=True, separators=(',',':')).encode()


def choose(rows):
    groups = collections.defaultdict(list)
    for t in rows:
        if len(t['Sites']) <= 16:
            groups[t['Package'], len(t['Sites']) != len(t['Hits'])].append(t)
    def key(t):
        return digest(('3840:'+t['Package']+'/'+t['Target']).encode())
    out = []
    for (_,hard),tasks in sorted(groups.items()):
        out.extend(sorted(tasks,key=key)[:4 if hard else 1])
    return sorted(out,key=key)


def project(root, task, arm, old, new):
    # Filter syntax-only selector call matches by the enclosing declaration,
    # with the same projection across tools. No types or diagnostics here.
    name = task['Name']
    target = task['Target']
    def run(*cmd):
        return sp.check_output(cmd,cwd=root,timeout=60,stderr=sp.PIPE,env=dict(os.environ, REPOMAP_EMBED='0'))
    if arm=='rg':
        found = run('rg','--no-config','--no-ignore','--hidden','--json','-g','*.go','-F',name,'.')
        files = {m['data']['path']['text'].removeprefix('./') for m in map(json.loads,found.splitlines()) if m['type']=='match'}
        return [i for i,s in enumerate(task['Sites']) if s['File'] in files]
    if arm=='trace':
        result = json.loads(run(old,'trace',target.split('#')[0],'--callers','--depth','1','--json'))
        callers = {(s['file'],s['line']) for depth,s,_ in result['tree'] if depth==1}
    elif arm=='impact':
        result = json.loads(run(new,'impact','--oracle',target))
        if result.get('target') != target:
            raise ValueError('unresolved')
        callers = {(f,int(n)) for f,n in (s.split('#')[0].rsplit(':',1) for s in result['callers'])}
    else:
        raise ValueError(arm)
    return [i for i,s in enumerate(task['Sites']) if (s['File'],int(s['Caller'].split('#')[0].split(':')[1])) in callers]


def prompt(root,t,ids,feedback):
    def line(s):
        b = (root/s['File']).read_bytes()
        off = s['Offset']
        start = b.rfind(b'\n',0,off)+1
        text = b[start:].split(b'\n',1)[0]
        left = text[:off-start].lstrip()[-58:]
        return (left + text[off-start:off-start+48]).decode(errors='replace')
    def label(s):
        return f"{s['File']}:{s['Line']}"
    choices = '\n'.join(f"{a}) {label(t['Sites'][i])} {line(t['Sites'][i])}" for a,i in zip(LABELS,ids))
    name = t['Name']
    return (f"Go package {t['Package']}. Rename method {name} to {name}Updated in {label(t['Def'])}: {line(t['Def'])}\n"
            'Apply this rename to all calls on that type, not other types. Candidate sites:\n' +
            (choices or '(none)') + '\n' + feedback +
            'Output tool action ALL, NONE or just the lowercase letters of ALL matching calls. No explanation.')


def chat(text,n,seed):
    choices = f' | [{LABELS[:n]}]+' if n else ''
    req = dict(model='local-coder',messages=[dict(role='user',content=text)],
               temperature=0,max_tokens=20,seed=seed,grammar='root ::= "ALL" | "NONE"'+choices)
    conn = http.client.HTTPConnection('127.0.0.1',18340,timeout=240)
    try:
        conn.request('POST','/v1/chat/completions',json.dumps(req),{'Content-Type':'application/json'})
        response = conn.getresponse()
        if response.status != 200:
            raise ValueError(response.status)
        raw = json.loads(response.read())
        usage = raw['usage']
        assert usage['prompt_tokens'] + usage['completion_tokens'] == usage['total_tokens']
        return dict(request=req,response=raw)
    finally:
        conn.close()


def decode(result,ids):
    choice = result['response']['choices'][0]
    if choice['finish_reason'] != 'stop':
        return None
    action = choice['message']['content']
    if action=='ALL': return ids
    if action=='NONE': return []
    if not action or len(action)!=len(set(action)) or set(action)-set(LABELS[:len(ids)]):
        return None
    return sorted(ids[LABELS.index(ch)] for ch in action)


def episode(i,t,root,arm,old,new,judge):
    result = dict(id=i,arm=arm,events=[])
    public = {k:v for k,v in t.items() if k!='Hits'}
    try:
        ids = project(root,public,arm,old,new)
    except (sp.SubprocessError,ValueError,KeyError) as err:
        result['error']=type(err).__name__
        ids=[]
    result['ids']=ids
    feedback = ''
    for turn in range(2):
        text = prompt(root,public,ids,feedback)
        before=time.monotonic()
        event = chat(text,len(ids),3840+2*i+turn)
        result['events'].append(event)
        event['ms']=round(1000*(time.monotonic()-before),3)
        edits = event['edits'] = decode(event,ids)
        if edits is None: break
        judge.stdin.write(encode(dict(Package=t['Package'],Target=t['Target'],Edits=edits))+b'\n')
        judge.stdin.flush()
        report = event['report'] = json.loads(judge.stdout.readline())
        if report['Pass'] or not ids: break
        feedback = (f"Previous selection {event['response']['choices'][0]['message']['content']} failed: "
                    f"{report['File']}:{report['Line']}: {report['Msg'][:160]}\nTry a replacement selection. ")
    return result


def main(old,new):
    if digest((ART/'coder15.gguf').read_bytes())!=GGUF: raise ValueError('model')
    RUN.mkdir(mode=0o700)
    work=RUN/'src'
    work.mkdir()
    judge = sp.Popen(['go','run','scope.go',work],stdin=sp.PIPE,stdout=sp.PIPE,
                     env=dict(os.environ,CGO_ENABLED='0',GOPROXY='off',GOTOOLCHAIN='local'))
    rows=[]
    while True:
        t=json.loads(judge.stdout.readline())
        if not t: break
        rows.append(t)
    panel=choose(rows)
    if len(rows)!=365 or len(panel)!=77: raise ValueError('scope')
    files = {str(f.relative_to(work)):digest(f.read_bytes()) for f in sorted(work.glob('*/*.go'))}
    meta=dict(frame=len(rows),frame_sha=digest(encode(rows)),sample_sha=digest(encode(panel)),
              files_sha=digest(encode(files)),files=len(files),old=digest(Path(old).read_bytes()),
              new=digest(Path(new).read_bytes()),model=GGUF)
    (RUN/'meta.json').write_bytes(encode(meta))
    (RUN/'panel.json').write_bytes(encode(panel))
    print(meta,flush=True)
    with (RUN/'raw.jsonl').open('xb') as f:
        for i,t in enumerate(panel):
            root=work/t['Package'].replace('/','_')
            arms=ARMS.copy()
            random.Random(i+3840).shuffle(arms)
            for arm in arms:
                result=episode(i,t,root,arm,old,new,judge)
                f.write(encode(result)+b'\n');f.flush();os.fsync(f.fileno())
                print(i,arm,len(result['events']),flush=True)
    judge.stdin.close()
    if judge.wait(): raise ValueError('judge')


if __name__=='__main__': main(*sys.argv[1:])
