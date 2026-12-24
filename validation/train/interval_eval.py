"""Frozen training inputs, open development diagnostics, no blind data."""
from collections import Counter, defaultdict
import json
from pathlib import Path
import sys
from tempfile import TemporaryDirectory
from time import perf_counter
import traceback

import numpy as np
import interval, native, paired, short, subject_dev, training
from run import dev, reports
from python_dev import panel


def evaluate(model, rows):
    groups = defaultdict(Counter)
    clocks = []
    for r in rows:
        raw = r['raw']
        start = perf_counter()
        plan = interval.predict(model,r['features'],raw,r['pool'])
        clocks.append(1000*(perf_counter()-start))
        pool = interval.candidates(model,r['features'],raw,r['pool'])
        dev.require([h['path'] for h in plan]==[h['path'] for h in raw],'changed slots')
        lines = lambda hits: sum(h['end']-h['start']+1 for h in hits)
        dev.require(lines(plan)<=lines(raw),'line budget')
        dev.require(all((h['path'],h['start'],h['end']) in pool for h in plan),'bad site')
        c = groups[r['repo']]
        gold = r['gold']
        labels = {(p,a,b) for p,ranges in gold.items() for a,b in ranges}
        eligible = labels & pool
        paired.update(c,raw,plan,gold)
        c['pool_exact_any'] += bool(eligible)
        c['pool_exact_multi_any'] += bool(eligible) and len(gold)>1
        c['pool_exact_labels'] += len(eligible)
        c['pool_exact_multiline_labels'] += sum(b>a for _,a,b in eligible)
        c['multiline_labels'] += sum(b>a for _,a,b in labels)
        for k,hits in [('raw',raw),('proposed',plan)]:
            c[k+'_exact_multiline_labels'] += len({(h['path'],h['start'],h['end']) for h in hits if h['start']<h['end']} & labels)
    result = Counter()
    for g in groups.values():
        result.update(g)
        for k in ('exact','overlap'):
            diff = g[k+'_wins']-g[k+'_losses']
            result[k+'_better_repos'] += diff>0
            result[k+'_worse_repos'] += diff<0
    return dict(result,plan_only_ms_p50_p95=np.percentile(clocks,[50,95]).tolist())


def main():
    binary = Path(sys.argv[1]).resolve(strict=True)
    out = Path(sys.argv[2])
    subject_dev.check_pins()
    prior = json.loads(Path('results/51571855002/summary.json').read_text())
    result = {}
    with TemporaryDirectory() as tmp:
        cache = Path(tmp)
        train = native.tagged('history',short.history(binary,training.samples(cache),short.TRAIN_SHA),1441)
        train += native.tagged('reports',native.collect(binary,reports.samples(cache)),472)
        seen = {r['repo'].lower() for r in train}
        model = interval.fit(train)
        (out/'model.json').write_text(json.dumps(model,allow_nan=False)+'\n')
        del train
        def test(key, rows, n):
            rows = list(rows)
            dev.require(len(rows)==n and not seen & {r['repo'].lower() for r in rows},'overlap or drift')
            totals = evaluate(model,rows)
            for k,v in totals.items():
                if (k in prior[key] and k.startswith('raw_')) or k in ('eligible','labels','multi'):
                    dev.require(prior[key][k]==v,'control drift')
            result[key] = totals
        tasks = list(native.diagnostic(binary,cache))
        for k in ('report_dev','subject_diag'):
            test(k,[r for r in tasks if r['group']==k],82)
        test('subject_dev',short.history(binary,subject_dev.samples(cache),subject_dev.EXPECTED_SHA256),514)
        test('python_dev',native.collect(binary,panel.samples(cache)),182)
    (out/'summary.json').write_text(json.dumps(result,indent=2,allow_nan=False)+'\n')


if __name__=='__main__':
    try:
        main()
    except Exception as e:
        frame=traceback.extract_tb(e.__traceback__)[-1]
        raise SystemExit(f'{type(e).__name__} at {Path(frame.filename).name}:{frame.lineno}') from None
