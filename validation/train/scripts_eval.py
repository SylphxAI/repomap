"""Open DEV geometry only, not a ranker. Receipts omit code and individual predictions."""
from collections import Counter,defaultdict
from itertools import chain
import json
from pathlib import Path
import sys
from tempfile import TemporaryDirectory
from time import perf_counter
import traceback

import scripts_join as j
from intent_eval import reports,subjects
from issue import reports as train_reports
from python_dev import panel
from run import capture,dev,training


def tally(c,gold,paths,refs):
    if not gold:
        return
    base=set(paths[:10])
    add=list(dict.fromkeys(p for p,a,b in refs if p not in base))
    multi=len(gold)>1
    missing=gold.keys()-base
    c['queries']+=1
    c['multi']+=multi
    c['ctrl']+=not missing
    c['ctrl_multi']+=multi and not missing
    c['total_new_paths']+=len(add)
    c['total_ranges']+=len(refs)
    labels={(p,a,b) for p,ranges in gold.items() for a,b in ranges or []}
    c['old_eligible']+=bool(labels)
    c['old_multi']+=bool(labels) and multi
    for n in (1,5,20,None):
        possible=bool(missing) and len(gold)<=10 and missing.issubset(add[:n])
        c[f'rescue_{n}']+=possible
        c[f'rescue_multi_{n}']+=possible and multi
        c[f'beyond100_{n}']+=possible and not gold.keys()<=set(paths[:100])
    for n in (10,100,None):
        exact=labels.intersection(refs[:n])
        every=bool(labels) and len(labels)<=10 and exact==labels
        c[f'exact_any_{n}']+=bool(exact)
        c[f'exact_multi_any_{n}']+=bool(exact) and multi
        c[f'exact_all_{n}']+=every
        c[f'exact_multi_all_{n}']+=every and multi


def run(binary,stream,n,rules):
    prior=None
    counts=defaultdict(Counter)
    for repo,base,files,cases,work in stream:
        if repo!=prior:
            j.parse.cache_clear()
            prior=repo
        rows=capture(binary,files,cases,paths_only=True)
        start=perf_counter()
        index=j.Join(files,rules)
        counts['time']['build_ms']+=1000*(perf_counter()-start)
        counts['time']['snapshots']+=1
        for (q,gold),row in zip(cases,rows,strict=True):
            for k,excluded in [('files',set()),('core',set(row['tests']))]:
                paths=[f['path'] for f in row[k]]
                start=perf_counter()
                t=index.proposals(q,paths,excluded)
                counts['time'][k+'_ms']+=1000*(perf_counter()-start)
                tally(counts[k],{p:v for p,v in gold.items() if p not in excluded},paths,t)
        del index
    dev.require(counts['files']['queries']==n,'wrong count')
    return counts


def main():
    binary=Path(sys.argv[1]).resolve(strict=True)
    with TemporaryDirectory() as root:
        stats,rules=j.grammar(chain(training.samples(Path(root)),train_reports.samples(Path(root))))
        result=dict(training=stats)
        for title,fn,n in [('reports',reports,82),('python',panel.samples,182),('subjects',subjects,514)]:
            result[title]=run(binary,fn(Path(root)),n,rules)
            print(title,n,flush=True)
    (Path(sys.argv[2])/'summary.json').write_text(json.dumps(result,indent=2,allow_nan=False)+'\n')


if __name__=='__main__':
    try:
        main()
    except Exception as e:
        frame=traceback.extract_tb(e.__traceback__)[-1]
        raise SystemExit(f'{type(e).__name__} at {Path(frame.filename).name}:{frame.lineno}') from None
