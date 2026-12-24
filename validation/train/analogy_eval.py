"""Optimistic rescue counts and one-slot challenge. Aggregate outputs only."""
from collections import Counter,defaultdict
import json
from pathlib import Path
import sys
from tempfile import TemporaryDirectory
from time import perf_counter
import traceback

import analogy
from intent_eval import reports,subjects
from python_dev import panel
from run import capture,dev


def tally(c,gold,paths,refs):
    if not gold:
        return
    pred,pool = analogy.select(paths,refs)
    dev.require(len(set(pred))==len(pred)<=10,'budget')
    c['queries']+=1
    c['has_refs']+=bool(refs)
    c['has_pool']+=bool(pool)
    c['change']+=paths[:10]!=pred
    multi = len(gold)>1
    c['multi']+=multi
    ok = gold.keys()<=set(paths[:10])
    now = gold.keys()<=set(pred)
    c['wins']+=now and not ok
    c['losses']+=ok and not now
    c['ctrl']+=ok
    c['ctrl_multi']+=multi and ok
    c['new']+=now
    c['new_multi']+=multi and now
    for n in (1,5,20):
        c[f'possible_{n}']+=not ok and len(gold)<=10 and gold.keys()<=set(paths[:10]+pool[:n])
    labels = {(p,a,b) for p,ranges in gold.items() for a,b in ranges or []}
    if labels:
        proposed=[t for t in refs if t[1]>0][:10]
        exact = labels.intersection(proposed)
        c['eligible']+=1
        c['slots']+=len(proposed)
        c['lines']+=sum(b-a+1 for p,a,b in proposed)
        c['exact_any']+=bool(exact)
        c['exact_all']+=exact==labels
        c['exact_multi_any']+=multi and bool(exact)
        c['exact_multi_all']+=multi and exact==labels
        c['overlap_any']+=any(p==f and a<=j and b>=i for p,a,b in proposed for f,i,j in labels)


def run(binary,stream,n):
    counts = defaultdict(Counter)
    for repo,base,files,cases,work in stream:
        rows = capture(binary,files,cases,paths_only=True)
        start = perf_counter()
        index = analogy.build(files)
        counts['time']['build_ms']+=1000*(perf_counter()-start)
        counts['time']['snapshots']+=1
        for (q,gold),row in zip(cases,rows,strict=True):
            for key,excluded in [('files',set()),('core',set(row['tests']))]:
                paths = [f['path'] for f in row[key]]
                start = perf_counter()
                t = [e for e in analogy.predict(index,q,paths) if e[0] not in excluded]
                counts['time'][key+'_ms']+=1000*(perf_counter()-start)
                tally(counts[key],{p:v for p,v in gold.items() if p not in excluded},paths,t)
    dev.require(counts['files']['queries']==n,'wrong count')
    return counts


def main():
    binary = Path(sys.argv[1]).resolve(strict=True)
    result = {}
    with TemporaryDirectory() as root:
        for title,fn,n in [('reports',reports,82),('python',panel.samples,182),('subjects',subjects,514)]:
            result[title] = run(binary,fn(Path(root)),n)
            print(title,n,flush=True)
    (Path(sys.argv[2])/'summary.json').write_text(json.dumps(result,indent=2,allow_nan=False)+'\n')


if __name__=='__main__':
    try:
        main()
    except Exception as e:
        frame=traceback.extract_tb(e.__traceback__)[-1]
        raise SystemExit(f'{type(e).__name__} at {Path(frame.filename).name}:{frame.lineno}') from None
