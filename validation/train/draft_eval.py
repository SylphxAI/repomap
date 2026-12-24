"""Open report comparison only, aggregate counts."""
from collections import Counter
from pathlib import Path
from tempfile import TemporaryDirectory
from time import perf_counter
import json
import sys
import traceback

from draft import Draft, predict, compare
from intent_eval import reports
from python_dev import panel
from run import capture, dev


def main():
    binary = Path(sys.argv[1]).resolve(strict=True)
    enc = Draft(sys.argv[3])
    summary = {}
    with TemporaryDirectory() as root:
        for title,fn,n in [('reports',reports,82),('python',panel.samples,182)]:
            c=Counter(); before=enc.tokens
            for _,_,files,cases,_ in fn(Path(root)):
                rows=capture(binary,files,cases,paths_only=True)
                for (q,gold),row in zip(cases,rows,strict=True):
                    start=perf_counter()
                    dev.require(bool(row["raw"]),"missing slate")
                    orders=predict(enc,q,row['raw'],files)
                    c['added_ms']+=1000*(perf_counter()-start)
                    compare(c,set(gold),orders)
            dev.require(c['queries']==n,'count')
            c['tokens']=enc.tokens-before
            summary[title]=c
            print(title,n,flush=True)
    (Path(sys.argv[2])/'summary.json').write_text(json.dumps(summary,indent=2,allow_nan=False)+'\n')


if __name__=='__main__':
    try:main()
    except Exception as e:
        frame=traceback.extract_tb(e.__traceback__)[-1]
        raise SystemExit(f'{type(e).__name__} at {Path(frame.filename).name}:{frame.lineno}') from None
