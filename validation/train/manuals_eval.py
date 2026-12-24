"""Can documentation connect an issue to a missing source path? Open DEV only."""
from collections import Counter
import json
from pathlib import Path
import sys
from tempfile import TemporaryDirectory
from time import perf_counter
import traceback

import manuals
from intent_eval import reports,subjects
from python_dev import panel
from run import capture,dev


def evaluate(binary,stream,control):
    info = Counter()
    for _,base,files,cases,work in stream:
        rows = capture(binary,files,cases,paths_only=True)
        start = perf_counter()
        index = manuals.build(work,base,files)
        info['trees'] += 1
        info['build_ms'] += 1e3*(perf_counter()-start)
        for (q,gold),row in zip(cases,rows,strict=True):
            slate = [f['path'] for f in row['files']]
            raw = slate[:10]
            start = perf_counter()
            paths = manuals.predict(index,q)
            info['predict_ms'] += 1e3*(perf_counter()-start)
            dev.require(len(paths)==len(set(paths)) and set(paths).issubset(files),'invalid path')
            info['queries'] += 1
            info['multi'] += len(gold)>1
            info['evidence'] += bool(paths)
            new = [p for p in paths if p not in raw]
            add = [p for p in paths[:5] if p not in raw][:min(2,max(0,len(raw)-3))]
            target = set(gold)
            ok = target.issubset(raw)
            for k,arm in [('control',raw),('manual',paths[:10]),('replace',raw[:len(raw)-len(add)]+add)]:
                yes = target.issubset(arm)
                info[k+'_top1'] += bool(arm) and arm[0] in target
                info[k+'_all10'] += yes
                info[k+'_multi10'] += yes and len(gold)>1
                info[k+'_wins'] += yes and not ok
                info[k+'_losses'] += ok and not yes
            for depth in (2,5,10,20):
                info[f'potential{depth}'] += not ok and len(gold)<=10 and target.issubset(raw+new[:depth])
                info[f'expansion{depth}'] += not target.issubset(slate) and len(gold)<=10 and target.issubset(slate+new[:depth])
    for k in ('queries','multi','control_top1','control_all10','control_multi10'):
        dev.require(info[k]==control[k],'native drift')
    return info


def main():
    binary = Path(sys.argv[1]).resolve(strict=True)
    out = Path(sys.argv[2])
    prior = json.loads(Path('results/51619099550/summary.json').read_bytes())
    result = {}
    with TemporaryDirectory() as scratch:
        for title,fn in [('reports',reports),('python',panel.samples),('subjects',subjects)]:
            result[title] = evaluate(binary,fn(Path(scratch)),prior[title]['files'])
            print(title,flush=True)
    (out/'summary.json').write_text(json.dumps(result,indent=2,allow_nan=False)+'\n')


if __name__=='__main__':
    try:
        main()
    except Exception as e:
        frame = traceback.extract_tb(e.__traceback__)[-1]
        raise SystemExit(f'{type(e).__name__} at {Path(frame.filename).name}:{frame.lineno}') from None
