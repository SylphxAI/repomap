"""Enrollment and task stimulus; no model, compiler or retrieval here."""
from collections import Counter
from hashlib import sha256
import json
from pathlib import Path
import sys

sys.path.insert(0,str(Path(__file__).resolve().parents[1]/'origin'))
import frame


def select(data, work):
    panel=[]
    def key(t): return (t['Package'],t['Target'])
    def order(t): return sha256(('route:'+'/'.join(key(t))).encode()).digest()
    excluded={key(t) for g in [*frame.GROUPS,'origin']
              for t in json.loads((Path('..')/g/'receipts/panel.json').read_bytes())}
    files = {str(f.relative_to(work)):sha256(f.read_bytes()).hexdigest() for f in work.glob('*/*/*.go')}
    fresh=[dict(t,group=g) for g in frame.GROUPS for t in data[g] if key(t) not in excluded]
    assert len(set(map(key,fresh)))==len(fresh)
    counts=Counter()
    for t in sorted(fresh,key=order):
        cat,pkg=frame.kind(t),t['Package']
        if counts[cat,pkg]>={'high':8,'moderate':2,'simple':1}[cat]: continue
        if cat=='simple' and counts[cat]>=24: continue
        counts[cat,pkg]+=1
        counts[cat]+=1
        panel.append(t)
    return panel,dict(frame_sha=frame.digest(data),frame={g:len(data[g]) for g in frame.GROUPS},
                      files_sha=frame.digest(files),files=len(files),sample_sha=frame.digest(panel),
                      n=len(panel),unused_targets=len(fresh),excluded_prior=len(excluded))


def stimulus(t):
    code=sha256(('route-v1:'+t['Package']+'/'+t['Target']).encode()).digest()
    level,topic=code[0]%4,code[1]%4
    message=['a debugging detail','an informational notice','a warning','an error'][level]
    domain=['network traffic','file system activity','a database transaction','a user interface event'][topic]
    tag=['DEBUG','INFO','WARN','ERROR'][level]+':'+['net','fs','db','ui'][topic]
    return message+' about '+domain,tag


if __name__=='__main__':
    work=Path(sys.argv[1])
    data={}
    for g in frame.GROUPS:
        *data[g],end=map(json.loads,(work/(g+'.jsonl')).read_bytes().splitlines())
        assert end is None
    panel,meta=select(data,work)
    print(meta)
    print(Counter(map(frame.kind,panel)),len({t['Package'] for t in panel}),len(set(stimulus(t) for t in panel)))
