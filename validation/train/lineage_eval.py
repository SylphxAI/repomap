"""Line origin diagnostics. Familiar open DEV panels; publish aggregate counts only."""
from collections import Counter
import json
from pathlib import Path
import sys
from tempfile import TemporaryDirectory
from time import perf_counter
import traceback

import lineage, paired
from intent_eval import reports, subjects
from python_dev import panel
from run import capture, dev


def score(c, raw, plan, pools, gold):
    paired.update(c,raw,plan,gold)
    labels={(p,a,b) for p,ranges in gold.items() for a,b in ranges}
    if not labels:
        return
    c['multiline_labels']+=sum(a<b for _,a,b in labels)
    c['proposed_multiline_labels']+=len({(h['path'],h['start'],h['end']) for h in plan if h['start']<h['end']} & labels)
    control={(h['path'],h['start'],h['end']) for h in raw}
    for n in (1,5,None):
        pool={k for slate in pools for k in slate[:n]}
        eligible=labels & pool
        key=f'pool{n}_'
        c[key+'size']+=len(pool)
        c[key+'labels']+=len(eligible)
        c[key+'multiline_labels']+=sum(a<b for _,a,b in eligible)
        c[key+'any']+=bool(eligible)
        c[key+'extra_any']+=bool(eligible) and not labels & control
        c[key+'extra_multi']+=bool(eligible) and not labels & control and len(gold)>1
        c[key+'all_multi_upper']+=len(gold)>1 and labels<=control|pool


def main():
    binary=Path(sys.argv[1]).resolve(strict=True)
    result={}
    prior=json.loads(Path('results/51571855002/summary.json').read_text())
    with TemporaryDirectory() as root:
        for name,fn,n in [('report_dev',lambda r: reports(r,ranges=True),82),
                           ('python_dev',panel.samples,182),('subject_dev',subjects,514)]:
            c=Counter()
            for _,base,files,cases,work in fn(Path(root)):
                rows=capture(binary,files,cases,paths_only=True)
                start=perf_counter()
                revs,terms,idf=lineage.history(work,base)
                blocks={}
                for (q,gold),row in zip(cases,rows,strict=True):
                    raw=row['raw'][:10]
                    for h in raw:
                        path=h['path']
                        if path not in blocks:
                            blocks[path]=lineage.groups(work,revs,terms,path,files[path])
                    plan,pools=lineage.predict(q,raw,terms,idf,blocks)
                    score(c,raw,plan,pools,gold)
                c['added_ms']+=1000*(perf_counter()-start)
            dev.require(c['eligible']+c['insertion_only']==n,'count')
            for k,v in c.items():
                if (k in prior[name] and k.startswith('raw_')) or k in ('eligible','labels','multi'):
                    dev.require(prior[name][k]==v,'control drift')
            result[name]=dict(c)
            print(name,n,flush=True)
    (Path(sys.argv[2])/'summary.json').write_text(json.dumps(result,indent=2,allow_nan=False)+'\n')


if __name__=='__main__':
    try:main()
    except Exception as e:
        frame=traceback.extract_tb(e.__traceback__)[-1]
        raise SystemExit(f'{type(e).__name__} at {Path(frame.filename).name}:{frame.lineno}') from None
