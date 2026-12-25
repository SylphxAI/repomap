"""Recruit files outside the native pool from partial queries. Training only."""
import argparse
from hashlib import sha256
import json
from math import log2
from pathlib import Path

import numpy as np
import currents_fit as cf
from lattice_data import Index, align, history
from perturb_data import readings, design

EXTRA = 32
SLOTS = 100+EXTRA


def collect(binary,files,queries):
    keys = list(dict.fromkeys(s for q in queries for s in [q]+readings(q) if s))
    if not keys:
        return
    rows = cf.capture(binary,files,[(s,{}) for s in keys],paths_only=True)
    lookup = dict(zip(keys,rows,strict=True))
    for q in queries:
        views = readings(q)
        candidates = [lookup[s] for s in dict.fromkeys(views) if s and s!=q]
        orders = [[f['path'] for f in lookup[s]['files']] if s else None for s in views]
        yield lookup[q],candidates,orders


def expand(native,partial):
    paths = [s['path'] for s in native['files']]
    rank, support, peak = {},{},{}
    for row in partial:
        for j,s in enumerate(row['files']):
            p = s['path']
            support[p] = support.get(p,0.)+1/log2(j+2)
            if j<rank.get(p,100):
                rank[p] = j
                peak[p] = s['x']
    prior = set(paths)
    novel = dict.fromkeys(p for p in rank if p not in prior)
    paths += sorted(novel,key=lambda p:-(1/log2(rank[p]+2)+.25*support[p]))[:EXTRA]
    pos = {p:i for i,p in enumerate(paths)}
    if len(pos)!=len(paths) or len(paths)>SLOTS:
        raise ValueError('bad union')
    links = {}
    for row in [native]+partial:
        ids = [pos.get(f['path']) for f in row['files']]
        for i,j,c,out,back,rare in row['pairs'][0]:
            a,b = ids[i],ids[j]
            if a is None or b is None or min(a,b)>=8: continue
            if a>b:
                a,b,out,back = b,a,back,out
            links.setdefault((a,b),[a,b,c,out,back,rare])
    return paths,list(links.values()),np.array([peak.get(p,[0.]*53) for p in paths],np.float32)


def features(index,source,query,native,partial,orders):
    paths,links,best = expand(native,partial)
    slate = native['files'].copy()
    n = len(slate)
    for j in range(n,len(paths)):
        a = np.zeros(53)
        a[41:50] = best[j,41:50]
        a[50:] = slate[0]['x'][50:]
        slate.append(dict(path=paths[j],x=a))
    x,m,z = align(index,source,query,slate,links)
    x[n:,0] = 100
    p = design(paths,orders)
    for i,probe in enumerate(orders):
        if probe is None: continue
        # Agreement with native leaders only; never let appended slots count.
        p[:,i,2] = len(set(probe[:10]) & set(paths[:min(10,n)]))/10
        pos = {s:j for j,s in enumerate(probe)}
        r = np.array([pos.get(s,100) for s in paths[n:]])
        p[n:,i,-2] = (100-r)/100
        p[n:,i,-1] = np.clip(np.log2(101/(r+1))/4,-1,1)
    return paths,(x,m,z,p,best)


def extract(args,i):
    repo,pin,ext = cf.PINS[i]
    work = args.bare/repo.replace('/','_')
    result = {}
    ref = args.ref/f'{i}.data'
    if sha256(ref.read_bytes()).hexdigest()!=json.loads(Path('lattice/screen.json').read_bytes())['digests'][str(i)]:
        raise ValueError('reference drift')
    dest,index = args.out/str(i),Index()
    with dest.open('xb') as f, ref.open('rb') as r:
        for j,(_,parent,files,cases) in enumerate(cf.src.scan(work,repo,pin,ext,result)):
            (query,gold), = cases
            (native,partial,orders), = collect(args.binary,files,[query])
            n = len(native['files'])
            if not n: continue
            index.refresh(files)
            paths,arrays = features(index,history(work,parent,files),query,native,partial,orders)
            y = np.array([int(p in gold) for p in paths]+[len(gold)])
            x,m,z,labels = (np.load(r,allow_pickle=False) for _ in range(4))
            a,b,c = arrays[:3]
            if (not np.array_equal(x[:,:70],a[:n,:70]) or not np.array_equal(z,c[:n])
                    or not np.array_equal(m,b[:n,:min(8,n)]) or not np.array_equal(labels[:-1],y[:n])
                    or labels[-1]!=len(gold)):
                raise ValueError('native drift')
            for field in (*arrays,y):
                np.save(f,field,allow_pickle=False)
            if j%50==0:
                print(i,j,flush=True)
        if r.peek(1) or result[repo]!=cf.EXPECTED[repo]:
            raise ValueError('training drift')
    dest.rename(dest.with_suffix('.data'))
    print('done',i,flush=True)


if __name__=='__main__':
    p = argparse.ArgumentParser(description=__doc__)
    for name in ['bare','binary','ref','out']:
        p.add_argument(name,type=Path)
    p.add_argument('indices',nargs='+',type=int)
    args = p.parse_args()
    args.binary = args.binary.resolve(strict=True)
    cf.src.check()
    for i in args.indices:
        extract(args,i)
