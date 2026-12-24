"""Open report and historical subject diagnostics. No label access until scoring."""
from collections import Counter,defaultdict
from functools import partial
import channel
from intent_eval import reports,subjects
import json
from pathlib import Path
import sys
from tempfile import TemporaryDirectory
from time import perf_counter
import traceback

import intent, training
from python_dev import panel
from run import capture, dev


def tally(c, gold, base, residual, past):
    if not gold:
        return
    c['queries'] += 1
    c['multi'] += len(gold)>1
    ok = gold.issubset(base[:10])
    new = channel.combine(base,residual,past)
    dev.require(len(set(new))==len(new),"duplicate")
    extra = [p for p in past if p not in base[:10]]
    for k,arm in [('control',base),('history',past),('combined',new)]:
        hit = gold.issubset(arm[:10])
        c[k+'_all10'] += hit
        c[k+'_multi10'] += hit and len(gold)>1
        c[k+'_top1'] += bool(arm) and arm[0] in gold
        c[k+'_wins'] += hit and not ok
        c[k+'_losses'] += ok and not hit
    c['rescue_pool5'] += not ok and len(gold)<=10 and gold.issubset(base[:10]+extra[:5])
    c['expansion_pool10'] += not gold.issubset(base) and len(gold)<=10 and gold.issubset(base+past[:10])


def run(binary, stream, n):
    counts = defaultdict(lambda:defaultdict(Counter))
    clocks = Counter()
    for repo,base,files,cases,work in stream:
        rows = capture(binary,files,cases,paths_only=True)
        start = perf_counter()
        history = channel.channel(files,intent.records(partial(training.git,work),base,files))
        clocks['build_ms'] += 1000*(perf_counter()-start)
        clocks['snapshots'] += 1
        clocks['docs'] += len(history[-1]) if history is not None else 0
        for (q,gold),row in zip(cases,rows,strict=True):
            for key,excluded in [('files',set()),('core',set(row['tests']))]:
                paths = [f['path'] for f in row[key]]
                start = perf_counter()
                residual,past = channel.predict(history,paths)
                clocks['search_ms'] += 1000*(perf_counter()-start)
                tally(counts[key][repo], set(gold)-excluded, paths, residual, [p for p in past if p not in excluded])
    result = dict(total_time=clocks)
    for key,groups in counts.items():
        c = Counter()
        for g in groups.values():
            c.update(g)
            c['project_win'] += g['combined_wins']>g['combined_losses']
            c['project_loss'] += g['combined_wins']<g['combined_losses']
        result[key] = dict(projects=len(groups),**c)
    dev.require(result['files']['queries']==n,'count drift')
    return result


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
