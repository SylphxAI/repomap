"""Independent fit, then open DEV panels with no gold or post-fix retrieval inputs."""
from collections import Counter, defaultdict
import json
from pathlib import Path
import sys
from tempfile import TemporaryDirectory
from time import perf_counter
import traceback

import direction
from intent_eval import reports,subjects
from python_dev import panel
from run import capture, dev


def tally(c, gold, base, orders):
    if not gold:
        return
    c['queries'] += 1
    c['multi'] += len(gold)>1
    ok = gold.issubset(base[:10])
    arms = [('control',base)]
    for key,order in zip(['lexical','ablated','direction'],orders,strict=True):
        blend = direction.combine(base,order)
        dev.require(len(set(blend))==len(blend) and blend[:3]==base[:3],'slate')
        arms.extend([(key+'_only',order),(key,blend)])
        outside = [p for p in order if p not in base[:10]]
        c[key+'_possible5'] += not ok and len(gold)<=10 and gold.issubset(base[:10]+outside[:5])
        c[key+'_expands'] += not gold.issubset(base) and len(gold)<=10 and gold.issubset(base+order[:10])
    for k,arm in arms:
        hit = gold.issubset(arm[:10])
        c[k+'_all10'] += hit
        c[k+'_multi10'] += hit and len(gold)>1
        c[k+'_wins'] += hit and not ok
        c[k+'_losses'] += ok and not hit
        c[k+'_absent_wins'] += hit and not gold.issubset(base)


def run(binary, stream, n, models):
    counts = defaultdict(lambda:defaultdict(Counter))
    prior = None
    ms = 0.
    for repo,base,files,cases,work in stream:
        if repo!=prior:
            cache = direction.Cache(models)
            prior = repo
        rows = capture(binary,files,cases,paths_only=True)
        start = perf_counter()
        results = list(direction.order(files,cache,[q for q,_ in cases]))
        ms += 1000*(perf_counter()-start)
        for (_,gold),row,orders in zip(cases,rows,results,strict=True):
            for key,excluded in [('files',set()),('core',set(row['tests']))]:
                paths = [f['path'] for f in row[key]]
                tally(counts[key][repo], set(gold)-excluded, paths,
                      [[p for p in o if p not in excluded] for o in orders])
    result = dict(added_ms=ms)
    for key,groups in counts.items():
        c = Counter()
        for g in groups.values():
            c.update(g)
            c['project_win'] += g['direction_wins']>g['direction_losses']
            c['project_loss'] += g['direction_wins']<g['direction_losses']
        result[key] = dict(projects=len(groups),**c)
    dev.require(result['files']['queries']==n,'count drift')
    return result


def main():
    binary = Path(sys.argv[1]).resolve(strict=True)
    with TemporaryDirectory() as root:
        start = perf_counter()
        stats,models = direction.train(Path(root))
        result = dict(training=stats,train_ms=1000*(perf_counter()-start))
        for title,fn,n in [('reports',reports,82),('python',panel.samples,182),('subjects',subjects,514)]:
            result[title] = run(binary,fn(Path(root)),n,models)
            print(title,n,flush=True)
    (Path(sys.argv[2])/'summary.json').write_text(json.dumps(result,indent=2,allow_nan=False)+'\n')


if __name__=='__main__':
    try:
        main()
    except Exception as e:
        frame=traceback.extract_tb(e.__traceback__)[-1]
        raise SystemExit(f'{type(e).__name__} at {Path(frame.filename).name}:{frame.lineno}') from None
