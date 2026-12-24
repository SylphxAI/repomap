"""Independent cross-encoder, same open panels and challenger as DENSE.md."""
from collections import Counter
from pathlib import Path
from tempfile import TemporaryDirectory
from time import perf_counter
import json
import sys
import traceback

from cross import Cross
from dense import inputs
from dense_eval import tally
from intent_eval import reports, subjects
from python_dev import panel
from run import capture, dev


def main():
    binary = Path(sys.argv[1]).resolve(strict=True)
    enc = Cross(sys.argv[3])
    summary = {}
    with TemporaryDirectory() as root:
        for title,fn,n in [('reports',reports,82),('python',panel.samples,182),('subjects',subjects,514)]:
            c=Counter(); before=enc.tokens
            for _,_,files,cases,_ in fn(Path(root)):
                rows=capture(binary,files,cases,paths_only=True)
                for (q,gold),row in zip(cases,rows,strict=True):
                    start=perf_counter()
                    texts,paths=inputs(q,row['raw'],files)
                    scores=enc.score(texts)
                    c['added_ms']+=1000*(perf_counter()-start)
                    tally(c,set(gold),paths,scores)
            dev.require(c['queries']==n,'count')
            c['tokens']=enc.tokens-before
            summary[title]={k.replace('dense_', 'cross_'):v for k,v in c.items()}
            print(title,n,flush=True)
    (Path(sys.argv[2])/'summary.json').write_text(json.dumps(summary,indent=2,allow_nan=False)+'\n')


if __name__=='__main__':
    try:main()
    except Exception as e:
        frame=traceback.extract_tb(e.__traceback__)[-1]
        raise SystemExit(f'{type(e).__name__} at {Path(frame.filename).name}:{frame.lineno}') from None
