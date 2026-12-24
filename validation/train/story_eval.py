"""Train only on opening reports. Evaluate paired top ten path sets on open DEV."""

from collections import Counter, defaultdict
import json
from pathlib import Path
import sys
from tempfile import TemporaryDirectory
from time import perf_counter
import traceback

import numpy as np
import story_features as sf
import story_inputs
import story_model as sm
from intent_eval import reports, subjects
from python_dev import panel
from run import capture, dev


def train(root,out):
    stats = Counter()
    start = perf_counter()
    seen = set()
    blocks = []
    it = story_inputs.samples(root)
    import itertools
    for repo,stream in itertools.groupby(it,key=lambda row:row[0]):
        dev.require(repo not in seen,'group drift')
        seen.add(repo)
        idx = sf.Index()
        xs,ys = [],[]
        dest = root/str(len(seen))
        with dest.open('xb') as f:
            for _,_,files,cases in stream:
                idx.refresh(files)
                for query,gold in cases:
                    paths,x,matrix = idx.slate(query)
                    xs.append(x)
                    ys.extend(int(p in gold) for p in paths)
                    np.save(f,matrix,allow_pickle=False)
                    stats['queries'] += 1
                    stats['all_in_pool'] += set(gold).issubset(paths)
                    stats['labels'] += len(gold)
        stats['rows'] += len(ys)
        stats['positives'] += sum(ys)
        blocks.append((np.concatenate(xs),np.array(ys),dest))
        print('training project',len(seen),stats['queries'],flush=True)
    dev.require(stats['queries']==5249 and len(blocks)==23,'input drift')
    stats['width'] = blocks[0][0].shape[1]
    models = sm.fit_all(blocks)
    for name,m in zip(['first','stack'],models,strict=True):
        m.save_model(str(out/(name+'.txt')))
    stats['seconds'] = perf_counter()-start
    return models,stats


def evaluate(models,binary,stream,control, *, index=sf.Index, infer=sm.infer):
    totals = Counter()
    groups = defaultdict(Counter)
    for repo,_,files,cases,_ in stream:
        rows = capture(binary,files,cases,paths_only=True)
        start = perf_counter()
        idx = index()
        idx.refresh(files)
        totals['build_ms'] += 1000*(perf_counter()-start)
        totals['trees'] += 1
        for (q,gold),row in zip(cases,rows,strict=True):
            base = [f['path'] for f in row['files']]
            start = perf_counter()
            paths,x,pairs = idx.slate(q)
            scores = infer(models,x,pairs)
            proposed = sm.blend(base,paths,scores)
            totals['predict_ms'] += 1000*(perf_counter()-start)
            raw = base[:10]
            plain = [paths[i] for i in np.argsort(-scores,kind='stable')[:len(raw)]]
            dev.require(len(proposed)==len(raw)==len(set(proposed)) and proposed[:3]==raw[:3]
                        and len(set(proposed)-set(raw))<=5,'budget drift')
            labels = set(gold)
            multi = len(labels)>1
            totals['queries'] += 1
            totals['multi'] += multi
            totals['swaps'] += len(set(proposed)-set(raw))
            totals['pool'] += labels.issubset(paths)
            totals['union'] += labels.issubset(paths+raw)
            for name,arm in [('control',raw),('plain',plain),('blend',proposed)]:
                totals[name+'_top1'] += bool(arm) and arm[0] in labels
                totals[name+'_all10'] += labels.issubset(arm)
                totals[name+'_multi10'] += multi and labels.issubset(arm)
                delta = int(labels.issubset(arm))-int(labels.issubset(raw))
                groups[repo][name] += delta
                totals[name+'_wins'] += delta>0
                totals[name+'_losses'] += delta<0
                totals[name+'_multi_wins'] += multi and delta>0
                totals[name+'_multi_losses'] += multi and delta<0
    for name in ['plain','blend']:
        totals[name+'_better'] = sum(g[name]>0 for g in groups.values())
        totals[name+'_worse'] = sum(g[name]<0 for g in groups.values())
    for k in ('queries','multi','control_top1','control_all10','control_multi10'):
        dev.require(totals[k]==control[k],'native drift')
    return totals


def main():
    binary = Path(sys.argv[1]).resolve(strict=True)
    out = Path(sys.argv[2])
    prior = json.loads(Path('results/51619099550/summary.json').read_bytes())
    result = {}
    with TemporaryDirectory() as scratch:
        root = Path(scratch)
        model,result['train'] = train(root,out)
        for title,fn in [('reports',reports),('python',panel.samples),('subjects',subjects)]:
            result[title] = evaluate(model,binary,fn(root),prior[title]['files'])
            print(title,flush=True)
    (out/'summary.json').write_text(json.dumps(result,indent=2,allow_nan=False)+'\n')


if __name__=='__main__':
    try:
        main()
    except Exception as e:
        frame = traceback.extract_tb(e.__traceback__)[-1]
        raise SystemExit(f'{type(e).__name__} at {Path(frame.filename).name}:{frame.lineno}') from None
