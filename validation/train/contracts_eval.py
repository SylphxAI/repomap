"""Reverse-call counterfactuals vs reverse-call expansion, Python development reports only."""
from collections import Counter
import json
from pathlib import Path
import sys
from tempfile import TemporaryDirectory
import traceback

from contracts import Index
from python_dev import panel
from run import capture, dev
from valueflow_eval import select, tally


def main():
    binary = Path(sys.argv[1]).resolve(strict=True)
    prior = json.loads(Path('results/51619099550/summary.json').read_bytes())['python']['files']
    result = {k:Counter() for k in ('control','contracts','collapsed','diagnostic')}
    diag = result['diagnostic']
    idx = Index()
    with TemporaryDirectory() as root:
        for _,_,files,cases,_ in panel.samples(Path(root)):
            rows = capture(binary,files,cases,paths_only=True)
            idx.refresh(files)
            for (query,labels),row in zip(cases,rows,strict=True):
                paths = [f['path'] for f in row['files']]
                native = paths[:10]
                arms = {'control':(native,[])}
                for name in ('contracts','collapsed'):
                    ranked = idx.rank(query,paths[:5],collapsed=name=='collapsed')
                    dev.require(len(ranked)==len(set(ranked))<=100 and set(ranked)<=files.keys()
                                and not set(ranked).intersection(paths[:5]),'invalid candidates')
                    arms[name] = select(paths,ranked)
                    diag[name+'_edges'] += bool(ranked)
                gold = set(labels)
                for name,(selected,options) in arms.items():
                    tally(result[name],gold,native,selected,options)
                full,simple = (set(arms[k][0]) for k in ('contracts','collapsed'))
                diag['set_changed'] += full!=simple
                diag['contracts_win'] += gold<=full and not gold<=simple
                diag['contracts_loss'] += not gold<=full and gold<=simple
    for k,out in [('queries','queries'),('multi','multi'),('control_all10','all10'),
                  ('control_multi10','multi10'),('control_top1','top1')]:
        dev.require(result['control'][out]==prior[k],'native drift')
    (Path(sys.argv[2])/'summary.json').write_text(json.dumps(result,indent=2,allow_nan=False)+'\n')


if __name__=='__main__':
    try:
        main()
    except Exception as e:
        frame = traceback.extract_tb(e.__traceback__)[-1]
        raise SystemExit(f'{type(e).__name__} at {Path(frame.filename).name}:{frame.lineno}') from None
