"""Development only. Distinct file ordering under native hybrid ranking."""
from collections import Counter, defaultdict
import json
import os
from pathlib import Path
from tempfile import TemporaryDirectory
import sys
import traceback

import numpy as np
import learn
from run import dev, capture, reports
from python_dev import panel
import short, subject_dev, training, transfer


def design(files):
    if not files:
        return np.empty((0, 53))
    x = np.asarray([f['x'] for f in files], dtype=np.float32)
    dev.require(x.shape[1] == 53 and np.isfinite(x).all(), 'features')
    return x


def examples(rows):
    for r in rows:
        for field in ('files', 'core'):
            gold = set(r['gold']) - (set(r['tests']) if field == 'core' else set())
            files = r[field]
            y = np.array([f['path'] in gold for f in files], dtype=float)
            if not y.any() or y.all():
                continue
            # Normalize each query, including reports with no test paths.
            yield design(files), y/y.sum()


def fit(rows, rounds=48):
    xs, ys = zip(*examples(rows))
    x = np.concatenate(xs)
    start = np.cumsum([0]+[len(y) for y in ys[:-1]])
    group = np.repeat(np.arange(len(ys)), [len(y) for y in ys])
    target = np.concatenate(ys)
    # Learn oblivious (symmetric) trees. All splits in one layer share a
    # feature and threshold; inference is three comparisons and a table read.
    edges = [np.unique(np.quantile(np.unique(col), np.arange(1,32)/32,method='nearest')) for col in x.T]
    buckets = np.array([np.searchsorted(e, col) for e,col in zip(edges,x.T)], dtype=np.int32)
    score = np.zeros(len(x))
    model = []
    for t in range(rounds):
        exp = np.exp(score)
        p = exp / np.add.reduceat(exp,start)[group]
        g, h = target-p, p*(1.-p)
        ids = np.zeros(len(x),dtype=np.int32)
        splits=[]
        for d in range(3):
            best = (-np.inf,0,0)
            for i,(b,e) in enumerate(zip(buckets,edges)):
                if len(e)==1:
                    continue
                key = (ids<<5)+b
                def histogram(w):
                    sums = np.bincount(key,w,minlength=32<<d).reshape(-1,32).cumsum(axis=1)
                    return sums[:,:-1],sums[:,[-1]]-sums[:,:-1]
                gl,gr = histogram(g)
                hl,hr = histogram(h)
                gain = (gl**2/(hl+6.)+gr**2/(hr+6.)).sum(axis=0)[:len(e)]
                j = int(np.argmax(gain))
                if gain[j] > best[0]:
                    best=(gain[j],i,j)
            _,i,j=best
            ids=2*ids+(buckets[i]>j)
            splits.append((i,float(edges[i][j])))
        value=.15*np.clip(np.bincount(ids,g,minlength=8)/(np.bincount(ids,h,minlength=8)+6.),-3.,3.)
        score+=value[ids]
        model.append((splits,value.tolist()))
    return model


def rank(model, files):
    x=design(files)
    score=np.zeros(len(x))
    for splits, values in model:
        ids=np.zeros(len(x),dtype=int)
        for i,cut in splits:
            ids=2*ids+(x[:,i]>cut)
        score+=np.asarray(values)[ids]
    return [files[i]['path'] for i in np.argsort(-score,kind='stable')]


def evaluate(model, rows, counts):
    for row in rows:
        for field in ('files','core'):
            base=[f['path'] for f in row[field]]
            order=rank(model,row[field])
            gold=set(row['gold'])-(set(row['tests']) if field=='core' else set())
            if not gold:
                continue
            dev.require(sorted(order)==sorted(base) and len(set(base))==len(base),'bad order')
            c=counts[row['group']+'_'+field][row['repo']]
            c['queries']+=1
            c['multi']+=len(gold)>1
            c['ceiling']+=gold.issubset(base)
            success=[]
            for key,paths in [('base',base),('model',order)]:
                ok=gold.issubset(paths[:10])
                success.append(ok)
                c[key+'_all10']+=ok
                c[key+'_top1']+=bool(paths) and paths[0] in gold
                c[key+'_multi10']+=ok and len(gold)>1
                c[key+'_rr_sum']+=next((1/i for i,p in enumerate(paths,1) if p in gold),0.)
            c['wins']+=success==[False,True]
            c['losses']+=success==[True,False]


def summarize(data):
    result={}
    for k,groups in data.items():
        totals=Counter()
        for g in groups.values():
            totals.update(g)
        delta=[g['model_all10']-g['base_all10'] for g in groups.values()]
        result[k]=dict(projects=len(groups),project_wins=sum(d>0 for d in delta),
                       project_losses=sum(d<0 for d in delta),**transfer.summarize(totals))
    return result


def collect(binary, snapshots):
    for repo,base,files,cases,_ in snapshots:
        for row in capture(binary,files,cases,paths_only=True):
            yield dict(repo=repo,**row)


def diagnostic(binary, scratch):
    tasks=dev.pins()
    dev.require(len(tasks)==82,'pins')
    for repo in dev.SCOPES:
        shard=[p for p in tasks if p['repo']==repo]
        with TemporaryDirectory(dir=scratch) as root:
            git=dev.fetch(repo,shard,root)
            for p in shard:
                files,changed,subject=dev.snapshot(git,p)
                queries=[dev.report(p,None),subject]
                for q in queries:
                    dev.require(not any(Path(f).name.lower() in q.lower() for f in changed),'filename')
                gold=dict.fromkeys(changed)
                if os.getenv('LENS'):
                    before=dev.source_tree(git,p['parent'],dev.SCOPES[repo])
                    after=dev.source_tree(git,p['fix'],dev.SCOPES[repo])
                    gold={f:training.ranges(root,before[f],after[f]) for f in sorted(changed)}
                cases=[(q,gold) for q in queries]
                for row,group in zip(capture(binary,files,cases,paths_only=True),['report_dev','subject_diag']):
                    yield dict(group=group,repo=repo,**row)


def tagged(group,rows,n):
    data=[dict(group=group,**r) for r in rows]
    dev.require(len(data)==n,'drift')
    print(group,len(data),flush=True)
    return data


def main():
    binary=Path(sys.argv[1]).resolve(strict=True)
    out=Path(sys.argv[2])
    subject_dev.check_pins()
    with TemporaryDirectory() as tmp:
        cache=Path(tmp)
        train=tagged('history_oof',short.history(binary,training.samples(cache),short.TRAIN_SHA),1441)
        train+=tagged('report_oof',collect(binary,reports.samples(cache)),472)
        counts=defaultdict(lambda: defaultdict(Counter))
        for tr,valid in learn.folds(train):
            evaluate(fit(tr),valid,counts)
        model=fit(train)
        (out/'model.json').write_text(json.dumps(model,allow_nan=False)+'\n')
        def test(rows):
            rows=list(rows)
            dev.require(not {r['repo'].lower() for r in train}&{r['repo'].lower() for r in rows},'overlap')
            evaluate(model,rows,counts)
        test(diagnostic(binary,cache))
        test(tagged('subject_dev',short.history(binary,subject_dev.samples(cache),subject_dev.EXPECTED_SHA256),514))
        test(tagged('python_dev',collect(binary,panel.samples(cache)),182))
        (out/'summary.json').write_text(json.dumps(summarize(counts),indent=2,allow_nan=False)+'\n')


if __name__=='__main__':
    try:
        main()
    except Exception as e:
        frame=traceback.extract_tb(e.__traceback__)[-1]
        raise SystemExit(f'{type(e).__name__} at {Path(frame.filename).name}:{frame.lineno}') from None
