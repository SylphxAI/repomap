"""Prospective eligibility and ordered sampling, independent of all retrievals."""
from collections import Counter
from hashlib import sha256
import json
from pathlib import Path
import sys

GROUPS = 'sign extend gochange revise residual'.split()


def digest(x):
    return sha256(json.dumps(x, sort_keys=True, separators=(',',':')).encode()).hexdigest()


def kind(t):
    n, m = len(t['Hits']), len(t['Sites'])
    return 'high' if m >= 2*n else 'moderate' if m > n else 'simple'


def select(frame, work):
    def key(t): return (t['Package'], t['Target'])
    excluded = {key(t) for g in GROUPS for t in json.loads((Path('..')/g/'receipts/panel.json').read_bytes())}
    files = {str(f.relative_to(work)):sha256(f.read_bytes()).hexdigest() for f in work.glob('*/*/*.go')}
    all_tasks = [dict(t, group=g) for g in GROUPS for t in frame[g] if key(t) not in excluded]
    assert len(set(map(key, all_tasks))) == len(all_tasks)
    eligible = [t for t in all_tasks if len({t['Sites'][i]['Caller'].rsplit('#',1)[1] for i in t['Hits']}) >= 2]
    counts = Counter()
    panel = []
    for t in sorted(eligible,key=lambda t:sha256(('origin:'+'/'.join(key(t))).encode()).digest()):
        cat, pkg = kind(t),t['Package']
        if counts[cat,pkg] >= (4 if cat=='high' else 1): continue
        if cat=='simple' and counts[cat]>=24: continue
        counts[cat,pkg] += 1
        counts[cat] += 1
        panel.append(t)
    meta = dict(frame_sha=digest(frame),frame={g:len(frame[g]) for g in GROUPS},
                files_sha=digest(files),files=len(files),sample_sha=digest(panel),n=len(panel),
                unused_targets=len(all_tasks),eligible=len(eligible),excluded_prior=len(excluded))
    return panel,meta


if __name__ == '__main__':
    work=Path(sys.argv[1])
    frame={}
    for g in GROUPS:
        *frame[g],end=map(json.loads,(work/(g+'.jsonl')).read_bytes().splitlines())
        assert end is None
    panel,meta=select(frame,work)
    print(json.dumps(meta,indent=2))
    print(Counter(map(kind,panel)),len({t['Package'] for t in panel}))
    print('non-ascii callers',sum(not s['Caller'].isascii() for t in panel for s in t['Sites']))
