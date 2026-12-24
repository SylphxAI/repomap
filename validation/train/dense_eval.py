"""One fixed diagnostic on open inputs; no training or exposure to benchmark data."""
from collections import Counter
from pathlib import Path
from tempfile import TemporaryDirectory
from time import perf_counter
import json
import sys
import traceback

from dense import Encoder, inputs, order
from intent_eval import reports, subjects
from python_dev import panel
from run import capture, dev


def tally(c, gold, files, scores):
    dev.require(len(gold) and len(files)==len(scores)<=24,'sizes')
    c['queries']+=1
    c['multi']+=len(gold)>1
    top=files[:10]
    ctrl=gold.issubset(top)
    miss=gold.difference(top)
    out=[files[i] for i in sorted(range(10,len(files)),key=lambda i:-scores[i])]
    full=gold.issubset(files) and len(gold)<=10
    c['possible']+=not ctrl and full
    c['two_possible']+=not ctrl and full and len(miss)<=2
    c['rescue_pool2']+=not ctrl and full and miss.issubset(out[:2])
    c['rescue_pool5']+=not ctrl and full and miss.issubset(out[:5])
    c['first_two_native']+=not ctrl and full and miss.issubset(files[10:12])
    pred=[files[i] for i in order(scores)]
    dev.require(len(pred)==len(top)==len(set(pred)) and pred[:5]==top[:5], 'budget')
    c['edited']+=pred!=top
    for k,paths in [('control',top),('candidate',pred),
                    ('dense',sorted(files,key=lambda p:-scores[files.index(p)])[:10])]:
        hit=gold.issubset(paths)
        c[k+'_all10']+=hit
        c[k+'_multi10']+=hit and len(gold)>1
        c[k+'_top1']+=bool(paths) and paths[0] in gold
        c[k+'_wins']+=hit and not ctrl
        c[k+'_losses']+=not hit and ctrl


def main():
    binary = Path(sys.argv[1]).resolve(strict=True)
    enc = Encoder(sys.argv[3])
    summary={}
    with TemporaryDirectory() as root:
        for title,fn,n in [('reports',reports,82),('python',panel.samples,182),('subjects',subjects,514)]:
            c=Counter();before=len(enc.cache),enc.tokens
            for _,_,files,cases,_ in fn(Path(root)):
                rows=capture(binary,files,cases,paths_only=True)
                for (q,gold),row in zip(cases,rows):
                    start=perf_counter()
                    texts,paths=inputs(q,row['raw'],files)
                    v=enc.encode(texts)
                    scores=(v[1:]@v[0]).tolist()
                    c['added_ms']+=1000*(perf_counter()-start)
                    tally(c,set(gold),paths,scores)
            dev.require(c['queries']==n,'count')
            c['new_texts']=len(enc.cache)-before[0];c['new_tokens']=enc.tokens-before[1]
            summary[title]=c
            print(title,n,flush=True)
    (Path(sys.argv[2])/'summary.json').write_text(json.dumps(summary,indent=2,allow_nan=False)+'\n')


if __name__=='__main__':
    try:main()
    except Exception as e:
        frame=traceback.extract_tb(e.__traceback__)[-1]
        raise SystemExit(f'{type(e).__name__} at {Path(frame.filename).name}:{frame.lineno}') from None
