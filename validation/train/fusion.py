"""Independent heading retrieval and file votes on open DEV only."""
from collections import Counter, defaultdict
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import sys
import traceback

from native import dev, diagnostic, collect, short, subject_dev, panel, tagged

ARMS = ['control','heading','ballot','both']


def evaluate(row, counts):
    dev.require(len(row['orders'])==2, 'missing filters')
    for i, arms in enumerate(row['orders']):
        tests = set(row['tests']) if i else set()
        gold = set(row['gold']) - tests
        dev.require(len(arms)==len(ARMS), 'missing treatment')
        if not gold:
            continue
        label = row['group'] + ('_core' if i else '_files')
        base = arms[0]
        ok0 = gold.issubset(base[:10])
        for name, paths in zip(ARMS, arms):
            dev.require(len(set(paths))==len(paths)<=100 and tests.isdisjoint(paths), 'invalid paths')
            c=counts[label][name][row['repo']]
            c['queries']+=1
            c['multi']+=len(gold)>1
            c['ceiling']+=gold.issubset(paths)
            c['top1']+=bool(paths) and paths[0] in gold
            ok=gold.issubset(paths[:10])
            c['all10']+=ok
            c['multi10']+=ok and len(gold)>1
            c['wins']+=ok and not ok0
            c['losses']+=ok0 and not ok
            c['recovered']+=ok and not gold.issubset(base)
            c['evicted']+=ok0 and not gold.issubset(paths)


def totals(counts):
    results={}
    for label, arms in counts.items():
        results[label]={}
        for name, repos in arms.items():
            c=Counter()
            for group in repos.values():
                c.update(group)
            results[label][name]=dict(projects=len(repos),project_wins=sum(g['wins']>g['losses'] for g in repos.values()),
                                     project_losses=sum(g['wins']<g['losses'] for g in repos.values()),**c)
    return results


def report(rows):
    counts=defaultdict(lambda:defaultdict(lambda:defaultdict(Counter)))
    for row in rows:
        evaluate(row,counts)
    return totals(counts)


def main():
    binary=Path(sys.argv[1]).resolve(strict=True)
    out=Path(sys.argv[2])
    subject_dev.check_pins()
    with TemporaryDirectory() as tmp:
        cache=Path(tmp)
        rows=list(diagnostic(binary,cache))
        dev.require(len(rows)==164,'diagnostic drift')
        rows+=tagged('subject_dev',short.history(binary,subject_dev.samples(cache),subject_dev.EXPECTED_SHA256),514)
        rows+=tagged('python_dev',collect(binary,panel.samples(cache)),182)
        result=report(rows)
        prior=json.loads(Path('results/51553380347/summary.json').read_text())
        for group,arms in result.items():
            for k in ('queries','multi','ceiling','all10','multi10','top1'):
                key='base_'+k if k in ('all10','multi10','top1') else k
                dev.require(arms['control'][k]==prior[group][key],f'control drift: {group} {k}')
        (out/'summary.json').write_text(json.dumps(result,indent=2,allow_nan=False)+'\n')


if __name__=='__main__':
    try:
        main()
    except Exception as e:
        frame=traceback.extract_tb(e.__traceback__)[-1]
        raise SystemExit(f'{type(e).__name__} at {Path(frame.filename).name}:{frame.lineno}') from None
