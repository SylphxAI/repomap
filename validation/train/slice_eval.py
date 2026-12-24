"""Contrastive static test slices, Python open development panel only."""
from collections import Counter, defaultdict
import json
from pathlib import Path
import sys
from tempfile import TemporaryDirectory
from time import perf_counter
import traceback

import slice
from intent_eval import tally
from python_dev import panel
from run import capture, dev


def main():
    binary = Path(sys.argv[1]).resolve(strict=True)
    counts = defaultdict(lambda:defaultdict(Counter))
    clocks = Counter()
    with TemporaryDirectory() as root:
        for repo,base,files,cases,_ in panel.samples(Path(root)):
            rows = capture(binary,files,cases,paths_only=True)
            start = perf_counter()
            index = slice.build(files)
            clocks['build_ms'] += 1000*(perf_counter()-start)
            clocks['snapshots'] += 1
            clocks['projected_tests'] += len(index[0])
            for (q,gold),row in zip(cases,rows,strict=True):
                start = perf_counter()
                prior = slice.predict(index,q)
                clocks['search_ms'] += 1000*(perf_counter()-start)
                clocks['empty'] += not prior
                dev.require(len(set(prior)) == len(prior) <= 100 and set(prior)<=files.keys(),'bad output')
                for key,excluded in [('files',set()),('core',set(row['tests']))]:
                    paths = [f['path'] for f in row[key]]
                    tally(counts[key][repo], set(gold)-excluded, paths, [p for p in prior if p not in excluded])
    result = dict(total_time=clocks)
    for key,groups in counts.items():
        c = Counter()
        for g in groups.values():
            c.update(g)
            c['project_win'] += g['combined_wins']>g['combined_losses']
            c['project_loss'] += g['combined_wins']<g['combined_losses']
        result[key] = dict(projects=len(groups),**{k.replace('history','slice'):v for k,v in c.items()})
    dev.require(result['files']['queries']==182 and result['files']['control_all10']==141,'count drift')
    (Path(sys.argv[2])/'summary.json').write_text(json.dumps(result,indent=2,allow_nan=False)+'\n')


if __name__=='__main__':
    try:
        main()
    except Exception as e:
        frame=traceback.extract_tb(e.__traceback__)[-1]
        raise SystemExit(f'{type(e).__name__} at {Path(frame.filename).name}:{frame.lineno}') from None
