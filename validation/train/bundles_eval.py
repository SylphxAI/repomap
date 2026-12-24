"""DEV only: jointly supported residual targets; archive counts only."""
from collections import Counter,defaultdict
from functools import partial
import json
from pathlib import Path
import sys
from tempfile import TemporaryDirectory
from time import perf_counter
import traceback

import bundles, intent, training
from intent_eval import reports, subjects
from python_dev import panel
from run import capture, dev


def tally(c, gold, paths, result, challengers, events):
    if not gold:
        return
    native = paths[:10]
    dev.require(len(native)==len(result)==len(set(result)) and result[:5]==native[:5], 'budget')
    residual = gold-set(native)
    delta = int(gold.issubset(result))-int(not residual)
    c['queries'] += 1
    c['multi'] += len(gold)>1
    c['swaps'] += len(set(result)-set(native))
    for name,arm in [('control',native),('predicted',result)]:
        ok = gold.issubset(arm)
        c[name+'_all10'] += ok
        c[name+'_multi10'] += ok and len(gold)>1
        c[name+'_top1'] += bool(arm) and arm[0] in gold
    c['wins'] += delta>0
    c['losses'] += delta<0
    if not residual or len(gold)>10:
        return
    c['miss'] += 1
    c['pool'] += residual.issubset(challengers)
    if len(residual)>3 or len(native)<6 or len(gold.union(native[:5]))>len(native):
        return
    c['possible'] += 1
    c['offered'] += residual.issubset(challengers)
    c['offered5'] += residual.issubset(challengers[:5])
    c['echo'] += any(residual<=s for s in events)
    c['strict_echo'] += any(residual<=s and s.intersection(gold-residual) for s in events)
    c['whole'] += any(gold<=s for s in events)


def evaluate(stream, binary, prior):
    agg = defaultdict(Counter)
    clocks = Counter()
    for repo,base,files,cases,work in stream:
        rows = capture(binary,files,cases,paths_only=True)
        start = perf_counter()
        history = list(intent.records(partial(training.git,work),base,files))
        clocks['history_ms'] += 1000*(perf_counter()-start)
        clocks['snapshots'] += 1
        clocks['events'] += len(history)
        for (_,gold),row in zip(cases,rows,strict=True):
            for k,exclude in [('files',set()),('core',set(row['tests']))]:
                paths = [f['path'] for f in row[k]]
                start = perf_counter()
                events = bundles.hypotheses(paths,bundles.assemble(history,exclude))
                result,options = bundles.predict(paths,events)
                clocks[k+'_ms'] += 1000*(perf_counter()-start)
                tally(agg[k],set(gold)-exclude,paths,result,options,events)
    for key in ('queries','multi','control_all10','control_multi10','control_top1'):
        dev.require(agg['files'][key]==prior[key],'native drift')
    return dict(**agg,time=clocks)


def main():
    binary = Path(sys.argv[1]).resolve(strict=True)
    prior = json.loads(Path('results/51619099550/summary.json').read_bytes())
    result = {}
    with TemporaryDirectory() as root:
        for title,fn in [('reports',reports),('python',panel.samples),('subjects',subjects)]:
            result[title] = evaluate(fn(Path(root)),binary,prior[title]['files'])
            print(title,flush=True)
    (Path(sys.argv[2])/'summary.json').write_text(json.dumps(result,indent=2,allow_nan=False)+'\n')


if __name__=='__main__':
    try:
        main()
    except Exception as e:
        frame = traceback.extract_tb(e.__traceback__)[-1]
        raise SystemExit(f'{type(e).__name__} at {Path(frame.filename).name}:{frame.lineno}') from None
