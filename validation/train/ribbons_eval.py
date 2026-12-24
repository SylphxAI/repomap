"""Open DEV test of a sequence model for line range advice, never file order."""
from collections import Counter, defaultdict
import json
from pathlib import Path
import sys
from tempfile import TemporaryDirectory
from time import perf_counter
import traceback

import torch
from safetensors.torch import save_file

import native, paired, ribbons, short, subject_dev, training
from run import dev, reports
from python_dev import panel


def main():
    binary = Path(sys.argv[1]).resolve(strict=True)
    out = Path(sys.argv[2])
    subject_dev.check_pins()
    prior = json.loads(Path('results/51571855002/summary.json').read_text())
    counts = defaultdict(lambda: defaultdict(Counter))
    with TemporaryDirectory() as tmp:
        cache = Path(tmp)
        train = native.tagged('history_train',short.history(binary,training.samples(cache),short.TRAIN_SHA),1441)
        train += native.tagged('report_train',native.collect(binary,reports.samples(cache)),472)
        torch.set_num_threads(2)
        model,stats = ribbons.fit(train)
        save_file(model.state_dict(),out/'model.safetensors')
        torch.set_num_threads(1)
        seen = {r['repo'].lower() for r in train}
        del train
        rows = list(native.diagnostic(binary,cache))
        dev.require(len(rows)==164,'diagnostic drift')
        rows += native.tagged('subject_dev',short.history(binary,subject_dev.samples(cache),subject_dev.EXPECTED_SHA256),514)
        rows += native.tagged('python_dev',native.collect(binary,panel.samples(cache)),182)
        dev.require(not seen&{r['repo'].lower() for r in rows},'overlap')
        for row in rows:
            raw = row['raw']
            start = perf_counter()
            hits = ribbons.predict(model,row['features'],raw,row['pool'])
            c = counts[row['group']][row['repo']]
            c['planner_ms'] += 1000*(perf_counter()-start)
            paired.update(c,raw,hits,row['gold'])
            labels = {(p,a,b) for p,ranges in row['gold'].items() for a,b in ranges if a<b}
            c['multiline_labels'] += len(labels)
            for arm,spans in [('raw',raw),('proposed',hits)]:
                paths = {h['path'] for h in spans}
                c[arm+'_paths'] += len(paths)
                c[arm+'_complete_in_raw'] += row['gold'].keys()<=paths
                c[arm+'_multiline_labels'] += len(labels&{(h['path'],h['start'],h['end']) for h in spans})
    summary = dict(training=stats)
    for key,groups in counts.items():
        totals = Counter()
        for g in groups.values():
            totals.update(g)
        for k,val in prior[key].items():
            if k.startswith('raw_') or k in ('eligible','labels','multi'):
                dev.require(totals[k]==val,'control drift')
        for name in ['exact','overlap']:
            delta = [g[name+'_wins']-g[name+'_losses'] for g in groups.values()]
            totals[name+'_better_repos'] = sum(d>0 for d in delta)
            totals[name+'_worse_repos'] = sum(d<0 for d in delta)
        summary[key] = totals
    (out/'summary.json').write_text(json.dumps(summary,indent=2,allow_nan=False)+'\n')


if __name__=='__main__':
    try:
        main()
    except Exception as e:
        frame = traceback.extract_tb(e.__traceback__)[-1]
        raise SystemExit(f'{type(e).__name__} at {Path(frame.filename).name}:{frame.lineno}') from None
