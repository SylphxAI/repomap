"""Transfer diagnostics for one rejected open-development run; no new model."""
from collections import Counter, defaultdict
from math import comb
import json
from pathlib import Path
import sys
from tempfile import TemporaryDirectory
import traceback

import torch

import perturb_eval as pe
from intent import build


def shifted(source, paths, tests):
    docs, idf, touches = source
    perm = {}
    for flag in (True,False):
        seq = [p for p in paths if (p in tests)==flag]
        perm.update(zip(seq,seq[1:]+seq[:1]))
    return ([(bag, sorted(perm.get(p,p) for p in names), age) for bag,names,age in docs],
            idf,Counter({perm.get(p,p):n for p,n in touches.items()}))


def partition(paths, tests):
    return (paths[:2]+sorted(paths[2:],key=tests.__contains__))[:10]


def placebo(paths, ten, tests, gold):
    if not gold.issubset(paths):
        return 0.
    if paths[:2]!=ten[:2] or len(set(ten))!=len(paths[:10]) or not set(ten)<=set(paths):
        raise ValueError('bad selection')
    prob = 1.
    for band in paths[2:10],paths[10:20],paths[20:]:
        for cell in set(band)&tests,set(band)-tests:
            prob *= comb(len(cell.intersection(ten)),len(cell & gold))/comb(len(cell),len(cell & gold))
    return prob


def tally(c, paths, tests, gold, predictions, touches):
    native = paths[:10]
    old = gold.issubset(native)
    ten = predictions['model']
    c.update(n=1, native=old, pool=gold.issubset(paths),
             touched=all(touches[p] for p in gold), slots=len(native),
             native_tests=len(tests.intersection(native)),
             removed_tests=len(tests.intersection(native)-set(ten)),
             added_tests=len(tests.intersection(ten)-set(native)))
    for arm, hit in [('placebo',placebo(paths,ten,tests,gold))]+[
            (name, int(gold.issubset(p))) for name,p in predictions.items()]:
        c[arm] += hit
        c[arm+'_won'] += hit if not old else 0
        c[arm+'_lost'] += (1-hit) if old else 0


def evaluate(model,binary,stream,control):
    groups = defaultdict(Counter)
    check = Counter()
    for _,base,files,cases,work in stream:
        idx = pe.Index()
        idx.refresh(files)
        source = pe.history(work,base,files)
        groups['history'].update(snapshots=1,with100=len(source[0])>=100)
        inputs = pe.collect(binary,files,[q for q,_ in cases])
        for (q,labels),(paths,row,probes) in zip(cases,inputs,strict=True):
            tests = set(row['tests'])
            predictions = {'partition':partition(paths,tests)}
            for name,h in [('model',source),('empty',build([])),('shift',shifted(source,paths,tests))]:
                predictions[name] = pe.infer(model,idx,h,q,paths,row,probes)
            pe.score(check,labels,paths,predictions['model'])
            gold = set(labels)
            group = 'with_test' if gold & tests else ('multi' if len(gold)>1 else 'single')
            for k in ('all',group):
                tally(groups[k],paths,tests,gold,predictions,source[2])
    if not check or any(control[k]!=v for k,v in check.items()):
        raise ValueError('replay drift')
    return groups


def main():
    torch.set_num_threads(1)
    torch.use_deterministic_algorithms(True)
    binary = Path(sys.argv[1]).resolve(strict=True)
    control = json.loads(Path('results/51691025516/summary.json').read_bytes())
    model = pe.load()
    with TemporaryDirectory() as work:
        result = {k:evaluate(model,binary,src(Path(work)),control[k])
                  for k,src in [('reports',pe.reports),('python',pe.panel.samples),('subjects',pe.subjects)]}
    (Path(sys.argv[2])/'summary.json').write_text(json.dumps(result,indent=2,allow_nan=False)+'\n')


if __name__=='__main__':
    try: main()
    except Exception as e:
        frame = traceback.extract_tb(e.__traceback__)[-1]
        raise SystemExit(f'{type(e).__name__} at {Path(frame.filename).name}:{frame.lineno}') from None
