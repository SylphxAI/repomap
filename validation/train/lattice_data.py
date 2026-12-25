"""Align query vocabulary with native static signals, ancestors and pair edges."""
import argparse
from pathlib import Path

import numpy as np
import currents_fit as cf
from currents import design,history
from tissue import Index, Query, WORDS, NX, encode, interactions


DM = NX+5


def align(index,source,query,slate,links):
    paths = [s['path'] for s in slate]
    x,edges = design(query,source,slate,links)
    docs,idf,_ = source
    positions = {p:i for i,p in enumerate(paths)}
    q = Query(query,index.df,len(index.docs))
    terms = {w.decode('ascii'):j for j,w in enumerate(q.words)}
    z = np.zeros((len(paths),WORDS,DM),dtype=np.float32)
    for i,p in enumerate(paths):
        if p in index.docs and terms:
            z[i,:len(terms),:NX] = interactions(index.docs[p],q)
    for bag,names,age in docs:
        common = bag & terms.keys()
        if not common:
            continue
        for name in names:
            i = positions.get(name)
            if i is None:
                continue
            for t in common:
                r = z[i,terms[t],NX:]
                r[0] = 1.
                r[1] += 1.
                r[2] += 1./len(names)
                r[3] = max(r[3], 1./(1.+age/100))
                r[4] = idf[t]/8.
    z[:,:,NX+1:NX+3] = np.log1p(z[:,:,NX+1:NX+3])/4.
    return x,edges,encode(z)


def extract(args,i,pins=cf.PINS,expected=cf.EXPECTED):
    repo,pin,ext = pins[i]
    work = args.bare/repo.replace('/','_')
    result = {}
    index = Index()
    dest = args.out/str(i)
    with dest.open('xb') as f:
        for j,(_,parent,files,cases) in enumerate(cf.src.scan(work,repo,pin,ext,result)):
            row, = cf.capture(args.binary,files,cases,paths_only=True)
            if not row['files']:
                continue
            index.refresh(files)
            source = history(work,parent,files)
            q,g = cases[0]
            x,m,z = align(index,source,q,row['files'],row['pairs'][0])
            y = np.asarray([int(p['path'] in g) for p in row['files']]+[len(g)])
            for a in (x,m,z,y):
                np.save(f,a,allow_pickle=False)
            if j%50==0:
                print('training',i,j,flush=True)
    if result[repo]!=expected[repo]:
        raise ValueError('input drift')
    dest.rename(dest.with_suffix('.data'))
    print('done',i,flush=True)


if __name__=='__main__':
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('bare',type=Path)
    p.add_argument('binary',type=Path)
    p.add_argument('out',type=Path)
    p.add_argument('indices',nargs='+',type=int)
    args = p.parse_args()
    args.binary = args.binary.resolve(strict=True)
    cf.src.check()
    for i in args.indices:
        extract(args,i)
