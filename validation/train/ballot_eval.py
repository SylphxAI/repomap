"""Disjoint matrix by repository; no per-repository totals in artifacts."""
from collections import Counter
from pathlib import Path
from tempfile import TemporaryDirectory
from time import perf_counter
import json
import sys
import traceback

from ballot import Local,predict
from intent_eval import reports
from python_dev import panel
from run import capture, dev
from whole import compare


def plan():
    groups=panel.groups()
    sizes=Counter(p['repo'] for p in dev.pins())
    if len(sizes)!=7 or len(groups)!=12 or sizes.keys() & groups.keys(): raise ValueError('panels')
    sizes.update({k:len(v) for k,v in groups.items()})
    bins=[{} for _ in range(6)]
    for repo in sorted(sizes,key=lambda x:(-sizes[x],x)):
        min(bins,key=lambda b:sum(b.values()))[repo]=sizes[repo]
    return bins


def merge(root):
    totals={'reports':Counter(),'python':Counter()}
    for ix,b in enumerate(plan()):
        rows=json.loads((root/f'out{ix}.json').read_text())
        if sum(row.get('queries',0) for row in rows.values())!=sum(b.values()): raise ValueError('missing rows')
        for k,row in rows.items(): totals[k].update(row)
    for k,n in [('reports',82),('python',182)]:
        if totals[k]['queries']!=n: raise ValueError('panel size')
    (root/'summary.json').write_text(json.dumps(totals,indent=2,allow_nan=False)+'\n')


def main():
    if sys.argv[1]=='merge': return merge(Path(sys.argv[2]))
    binary=Path(sys.argv[1]).resolve(strict=True)
    root=Path(sys.argv[2])
    ix=int(sys.argv[3])
    batch=plan()[ix]
    summary={}
    groups=panel.groups()
    def python(cache):
        for r,rows in groups.items():
            if r not in batch: continue
            with TemporaryDirectory(dir=cache) as directory:
                panel.fetch(directory,r,rows[0]['pin'])
                yield from panel.replay(directory,r,rows)
    seen=Counter()
    with TemporaryDirectory() as work:
        for key,source in [('reports',lambda root:reports(root,include=batch)),('python',python)]:
            model=Local()
            c=Counter()
            for repo,_,files,cases,_ in source(Path(work)):
                rows=capture(binary,files,cases,paths_only=True)
                for (query,gold),row in zip(cases,rows,strict=True):
                    seen[repo]+=1
                    dev.require(bool(row['raw']),'missing slate')
                    start=perf_counter()
                    orders=predict(model,query,row['raw'],files)
                    c['added_ms']+=1000*(perf_counter()-start)
                    compare(c,set(gold),orders)
            c.update(forward=model.tokens,cache=model.cache,calls=model.calls)
            summary[key]=c
            model.http.close()
    if seen!=batch: raise ValueError('counts')
    (root/f'out{ix}.json').write_text(json.dumps(summary,indent=2,allow_nan=False)+'\n')


if __name__=='__main__':
    try: main()
    except Exception as e:
        frame=traceback.extract_tb(e.__traceback__)[-1]
        raise SystemExit(f'{type(e).__name__} at {Path(frame.filename).name}:{frame.lineno}') from None
