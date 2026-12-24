"""Collect paired numeric footprints and verify native inputs before fitting."""
import argparse
from hashlib import sha256
import json
from pathlib import Path

import numpy as np
import currents_fit as cf
from footprint import differences,design


def extract(args,i):
    repo,pin,ext = cf.PINS[i]
    work = args.bare/repo.replace('/','_')
    result,cache,known = {},{},{}
    ref = args.ref/f'{i}.data'
    if sha256(ref.read_bytes()).hexdigest()!=json.loads(Path('lattice/screen.json').read_bytes())['digests'][str(i)]:
        raise ValueError('reference drift')
    dest = args.out/str(i)
    with dest.open('xb') as f, ref.open('rb') as r:
        for j,(_,parent,files,cases) in enumerate(cf.src.scan(work,repo,pin,ext,result)):
            (query,gold), = cases
            row, = cf.capture(args.binary,files,[(query,{})],paths_only=True)
            slate = row['files']
            paths = [s['path'] for s in slate]
            if not paths:
                continue
            x,_,_,y = (np.load(r,allow_pickle=False) for _ in range(4))
            if (not np.array_equal(x[:,1:54],np.array([s['x'] for s in slate],np.float32))
                    or not np.array_equal(y,[int(p in gold) for p in paths]+[len(gold)])):
                raise ValueError('native drift')
            rows = differences(work,parent,files,cache)
            np.save(f,design(rows,query,files,paths,known),allow_pickle=False)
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
