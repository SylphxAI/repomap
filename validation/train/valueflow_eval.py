"""Python DEV only: paired ranker, slot collapse and headroom with a locked prefix."""
from collections import Counter
import json
from pathlib import Path
import resource
import sys
from tempfile import TemporaryDirectory
from time import perf_counter
import traceback

from python_dev import panel
from run import capture, dev
from valueflow import Index


def select(paths, ranked):
    native = paths[:10]
    options = [p for p in ranked if p not in native][:5]
    # Discount weak matches. The top five are locked, even against strong agreement.
    a = {p: 1/(5+i) for i,p in enumerate(paths)}
    b = {p: 1/(5+i) for i,p in enumerate(ranked)}
    def score(p):
        return a.get(p,0) + b.get(p,0)
    tail = native[5:]
    for p in sorted(options,key=lambda p:-score(p))[:min(3,len(tail))]:
        # Never evict an accepted challenger; original order breaks ties.
        worst = min((x for x in reversed(tail) if x in native),key=score)
        if score(p)<=score(worst):
            break
        tail.remove(worst)
        tail.append(p)
    return native[:5]+tail, options


def tally(c, gold, native, result, options):
    swaps = len(set(result)-set(native))
    dev.require(len(native)==len(result)==len(set(result)) and swaps<=3 and
                result[:5]==native[:5] and set(result)-set(native)<=set(options),'budget')
    residual = gold-set(native)
    possible = bool(residual) and len(residual)<=3 and len(gold.union(native[:5]))<=len(native)
    ok = gold.issubset(result)
    c['queries'] += 1
    c['multi'] += len(gold)>1
    c['swaps'] += swaps
    c['abstain'] += swaps==0
    c['possible'] += possible
    c['offered5'] += possible and residual.issubset(options)
    c['all10'] += ok
    c['multi10'] += ok and len(gold)>1
    c['top1'] += bool(result) and result[0] in gold
    c['wins'] += ok and bool(residual)
    c['losses'] += not ok and not residual
    c['multi_wins'] += ok and bool(residual) and len(gold)>1
    c['multi_losses'] += not ok and not residual and len(gold)>1


def main():
    binary = Path(sys.argv[1]).resolve(strict=True)
    prior = json.loads(Path('results/51619099550/summary.json').read_bytes())['python']['files']
    result = {k:Counter() for k in ('control','slots','collapsed','diagnostic')}
    diag = result['diagnostic']
    idx = Index()
    with TemporaryDirectory() as root:
        for _,_,files,cases,_ in panel.samples(Path(root)):
            rows = capture(binary,files,cases,paths_only=True)
            start = perf_counter()
            idx.refresh(files)
            diag['refresh_ms'] += 1000*(perf_counter()-start)
            diag['snapshots'] += 1
            diag['definitions'] += len(idx.defs)
            for (query,labels),row in zip(cases,rows,strict=True):
                paths = [f['path'] for f in row['files']]
                native = paths[:10]
                arms = {'control':(native,[])}
                for name in ('slots','collapsed'):
                    start = perf_counter()
                    ranked = idx.rank(query,collapsed=name=='collapsed')
                    arms[name] = select(paths,ranked)
                    diag[name+'_ms'] += 1000*(perf_counter()-start)
                gold = set(labels)
                for name,(selected,options) in arms.items():
                    tally(result[name],gold,native,selected,options)
                slots,collapsed = (set(arms[k][0]) for k in ('slots','collapsed'))
                diag['set_changed'] += slots!=collapsed
                diag['slots_win'] += gold<=slots and not gold<=collapsed
                diag['slots_loss'] += gold<=collapsed and not gold<=slots
    for k,out in [('queries','queries'),('multi','multi'),('control_all10','all10'),
                  ('control_multi10','multi10'),('control_top1','top1')]:
        dev.require(result['control'][out]==prior[k],'native drift')
    diag['process_maxrss_kib'] = resource.getrusage(resource.RUSAGE_SELF).ru_maxrss
    (Path(sys.argv[2])/'summary.json').write_text(json.dumps(result,indent=2,allow_nan=False)+'\n')


if __name__=='__main__':
    try:
        main()
    except Exception as e:
        frame = traceback.extract_tb(e.__traceback__)[-1]
        raise SystemExit(f'{type(e).__name__} at {Path(frame.filename).name}:{frame.lineno}') from None
