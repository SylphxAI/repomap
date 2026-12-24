"""Collect anonymous training slates and measure outside-slate opportunity."""
import argparse
import os
from pathlib import Path

import numpy as np
import currents_fit as cf
import currents
import deltas


def extract(args,i):
    repo,pin,ext = cf.PINS[i]
    work = args.bare/repo.replace('/','_')
    cache,result = {},{}
    dest = args.out/str(i)
    with dest.open('xb') as f:
        for j,(_,parent,files,cases) in enumerate(cf.src.scan(work,repo,pin,ext,result)):
            row, = cf.capture(args.binary,files,cases,paths_only=True)
            if not row['files']:
                continue
            source,edits = deltas.history(work,parent,files,cache)
            q,g = cases[0]
            x,_ = currents.design(q,source,row['files'],row['pairs'][0])
            paths = [s['path'] for s in row['files']]
            z,outside = deltas.signals(edits,q,paths)
            y = np.asarray([int(p in g) for p in paths]+[len(g),len(outside),len(set(outside)&g.keys())])
            for a in (x,z,y):
                np.save(f,a,allow_pickle=False)
            if j%50==0:
                print('training',i,j,len(cache),flush=True)
    if result[repo]!=cf.EXPECTED[repo]:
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
    if os.getenv('NATIVE')!='1':
        p.error('requires NATIVE=1')
    cf.src.check()
    for i in args.indices:
        extract(args,i)
