"""Optimistic rejection filter for old edit interventions. Public DEV only."""
from collections import Counter
import json
from pathlib import Path
import sys
from tempfile import TemporaryDirectory
import traceback

import interventions
from python_dev import panel
from run import capture, dev


def main():
    binary=Path(sys.argv[1]).resolve(strict=True)
    c=Counter()
    with TemporaryDirectory() as root:
        for repo,base,files,cases,work in panel.samples(Path(root)):
            rows=capture(binary,files,cases,paths_only=True)
            for (q,gold),row in zip(cases,rows,strict=True):
                paths=list(dict.fromkeys(h['path'] for h in row['raw']))
                dev.require(paths,'empty slate')
                enabled,slate=interventions.rank(files,q,paths)
                raw={(h['path'],h['start'],h['end']) for h in row['raw'][:10]}
                labels={(p,a,b) for p,ranges in gold.items() for a,b in ranges}
                add=list(dict.fromkeys(p for p,a,b in slate if p not in paths[:10]))
                c['count']+=1
                c['multi']+=len(gold)>1
                c['cue']+=enabled
                c['intervention']+=bool(slate)
                c['options']+=len(slate)
                c['all10']+=gold.keys()<=set(paths[:10])
                c['exact']+=bool(raw & labels)
                for n in (1,10,50,None):
                    hits=set(slate[:n]) & labels
                    c[f'proposed_{n}']+=bool(hits)
                    c[f'extra_{n}']+=bool(hits) and not raw & labels
                    c[f'extra_multi_{n}']+=bool(hits) and not raw & labels and len(gold)>1
                    c[f'extra_in_raw_paths_{n}']+=not raw & labels and any(p in {h[0] for h in raw} for p,a,b in hits)
                    missing=gold.keys()-set(paths[:10])
                    c[f'rescue_all10_{n}']+=bool(missing) and missing<=set(add[:n])
    dev.require((c['count'],c['multi'],c['exact'],c['all10'])==(182,40,6,141),'drift')
    (Path(sys.argv[2])/'summary.json').write_text(json.dumps(c,indent=2,allow_nan=False)+'\n')


if __name__=='__main__':
    try:main()
    except Exception as e:
        frame=traceback.extract_tb(e.__traceback__)[-1]
        raise SystemExit(f'{type(e).__name__} at {Path(frame.filename).name}:{frame.lineno}') from None
