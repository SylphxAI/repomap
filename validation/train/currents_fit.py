"""Offline training from the locked Story corpus. No DEV or benchmark data."""
import argparse
from collections import Counter
from hashlib import sha256
import json
from pathlib import Path
from tempfile import TemporaryDirectory

import numpy as np
import currents
from run import capture
import story_inputs as src
import story_model as sm
import training

PINS = src.PINS
ROOT = Path(__file__).parent
EXPECTED = json.loads((ROOT/'story_digest.json').read_bytes())


def extract(work, binary, i, f):
    repo,pin,ext = PINS[i]
    result = {}
    for _,parent,files,cases in src.scan(work,repo,pin,ext,result):
        h = currents.history(work,parent,files)
        row, = capture(binary,files,cases,paths_only=True)
        if not row['files']:
            continue
        q,g = cases[0]
        x,m = currents.design(q,h,row['files'],row['pairs'][0])
        y = np.asarray([int(p['path'] in g) for p in row['files']]+[len(g)])
        for data in (x,m,y):
            np.save(f,data,allow_pickle=False)
    if result[repo]!=EXPECTED[repo]:
        raise ValueError('training input drift')


def collect(root,binary,indices):
    for i in indices:
        repo,pin,_ = PINS[i]
        dest = root/str(i)
        with TemporaryDirectory() as work, dest.open('xb') as f:
            training.git(work,'init','-q','--bare','--template=')
            training.git(work,'fetch','-q','--depth=8500','--no-tags','--no-recurse-submodules',
                         '--no-auto-maintenance',f'https://github.com/{repo}.git',pin)
            extract(work,binary,i,f)
        dest.rename(dest.with_suffix('.data'))
        print('training project',i,flush=True)


def read(root,i,ablate):
    with (root/f'{i}.data').open('rb') as f:
        while f.peek(1):
            x,m,y = (np.load(f,allow_pickle=False) for _ in range(3))
            if (len(y)!=len(x)+1 or not 1<=y[-1]<=8 or not 0<=sum(y[:-1])<=y[-1]
                    or not np.isfinite(x).all() or not np.isfinite(m).all()):
                raise ValueError('bad training slate')
            if ablate:
                x,m = currents.static(x,m)
            yield x,m,y[:-1],int(y[-1])


def fit(root,indices,ablate):
    stats = Counter()
    blocks = []
    with TemporaryDirectory() as tmp:
        for i in indices:
            dest = Path(tmp)/str(i)
            xs,ys = [],[]
            with dest.open('xb') as f:
                for x,m,y,total in read(root,i,ablate):
                    xs.append(x)
                    ys.extend(y)
                    np.save(f,m,allow_pickle=False)
                    stats['labels'] += total
                    stats['all_in_pool'] += int(y.sum()==total)
                    stats['positives'] += int(sum(y))
            stats['projects'] += 1
            stats['enrolled'] += EXPECTED[PINS[i][0]][0]
            stats['nonempty'] += len(xs)
            stats['files'] += len(ys)
            # A project may use only extensions unsupported by the engine.
            # Keep its block (including its fold position) even when empty.
            blocks.append((np.concatenate(xs) if xs else None,np.array(ys,dtype=np.int64),dest))
        sample = next(x for x,_,_ in blocks if x is not None)
        stats['width'] = sample.shape[1]
        blocks = [(x if x is not None else sample[:0],y,dest) for x,y,dest in blocks]
        return sm.fit_all(blocks),stats


def screen(root,models,indices):
    stats = Counter()
    for i in indices:
        c = Counter()
        for x,m,y,total in read(root,i,False):
            c['nonempty'] += 1
            c['multi_nonempty'] += total>1
            paths = list(range(len(x)))
            # Native is_test is the fifth-from-last of 53 signal outputs.
            arms = {'control':paths[:10], 'skip_tests':[p for p in paths if not x[p,49]][:10]}
            for k,model in models.items():
                inputs = currents.static(x,m) if k=='static' else (x,m)
                logits = sm.infer(model,*inputs)
                arms[k] = sm.blend(paths,paths,logits)
            all10 = {k:int(y[arm].sum()==total) for k,arm in arms.items()}
            for k,success in all10.items():
                c[k+'_all10'] += success
                c[k+'_multi10'] += success*(total>1)
                c[k+'_wins'] += all10['history']>success
                c[k+'_losses'] += all10['history']<success
        enrolled,multi = EXPECTED[PINS[i][0]][:2]
        if c['nonempty']>enrolled or c['multi_nonempty']>multi:
            raise ValueError('sample drift')
        c.update(queries=enrolled,multi=multi,projects=1)
        stats.update(c)
        for k in ('control','static','skip_tests'):
            stats[k+'_better'] += c[k+'_wins']>c[k+'_losses']
            stats[k+'_worse'] += c[k+'_wins']<c[k+'_losses']
    return stats


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('action',choices=['collect','screen','freeze'])
    parser.add_argument('root',type=Path)
    parser.add_argument('--binary',type=Path)
    parser.add_argument('--indices',nargs='+',type=int)
    parser.add_argument('--out',type=Path)
    args = parser.parse_args()
    src.check()
    indices = range(len(PINS))
    if args.action=='collect':
        return collect(args.root,args.binary.resolve(strict=True),args.indices or indices)
    held = [i for i in indices if i%4==1] if args.action=='screen' else []
    learn = [i for i in indices if i not in held]
    report = {'fit_indices':learn,'held_indices':held,'digests':{
        str(i):sha256((args.root/f'{i}.data').read_bytes()).hexdigest() for i in indices}}
    models = {}
    for name in ('history','static'):
        models[name],report[name] = fit(args.root,learn,name=='static')
        if not held:
            for j,model in enumerate(models[name]):
                model.save_model(str(args.out/f'{name}-{j}.txt'))
    if held:
        report['held'] = screen(args.root,models,held)
    (args.out/(args.action+'.json')).write_text(json.dumps(report,indent=2,allow_nan=False)+'\n')


if __name__=='__main__':
    main()
