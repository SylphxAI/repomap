"""Freeze anonymous line choices and old-side spans from training reports."""
import argparse
import json
import os
from pathlib import Path

import numpy as np
import currents_fit as cf
import jointline as model


def record(f,raw,groups,x,gold):
    paths = dict.fromkeys([h['path'] for h in raw]+list(gold))
    ids = {p:i for i,p in enumerate(paths)}
    data = dict(raw=[(ids[h['path']],h['start'],h['end']) for h in raw],
                gold=[(ids[p],spans) for p,spans in gold.items()],
                sizes=[len(g) for g in groups])
    f.write(json.dumps(data).encode()+b'\n')
    np.save(f,x,allow_pickle=False)


def extract(args,i):
    repo,pin,ext = cf.PINS[i]
    work = args.bare/repo.replace('/','_')
    result,cache = {},{}
    dest = args.out/str(i)
    with dest.open('xb') as f:
        for j,(_,parent,files,cases) in enumerate(cf.src.scan(work,repo,pin,ext,result)):
            (q,gold), = cases
            row, = cf.capture(args.binary,files,[(q,{})],paths_only=True)
            raw = row['raw'][:10]
            paths = {h['path'] for h in raw}
            changes = model.history(work,parent,files,paths,cache) if raw else []
            groups,x = model.encode(files,raw,q,changes)
            record(f,raw,groups,x,gold)
            if j%50==0:
                print(i,j,flush=True)
    if result[repo]!=cf.EXPECTED[repo]:
        raise ValueError('input drift')
    dest.rename(dest.with_suffix('.data'))
    print('done',i,flush=True)


if __name__=='__main__':
    p = argparse.ArgumentParser(description=__doc__)
    for key in ('bare','binary','out'):
        p.add_argument(key,type=Path)
    p.add_argument('indices',nargs='+',type=int)
    args = p.parse_args()
    args.binary = args.binary.resolve(strict=True)
    cf.src.check()
    if not os.getenv('WITNESS') or not os.getenv('NATIVE'):
        raise ValueError('need native contexts')
    for i in args.indices:
        extract(args,i)
