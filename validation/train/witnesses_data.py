"""Screen the frozen six training projects. Save only aggregate observations."""
import argparse
from collections import Counter
from hashlib import sha256
import json
import os
from pathlib import Path

import numpy as np
import currents_fit as cf
import currents
from witnesses import TestIndex,attribute,score

PANEL = (1,5,9,13,17,21)


def extract(args,i,masked=False):
    repo,pin,ext = cf.PINS[i]
    work = args.bare/repo.replace('/','_')
    result = {}
    if masked:
        from cloze import Calls
        index = Calls()
    else:
        index = TestIndex()
    dest = args.out/str(i)
    check = json.loads((cf.ROOT/'currents/screen.json').read_bytes())['digests'][str(i)]
    if sha256((args.ref/f'{i}.data').read_bytes()).hexdigest()!=check:
        raise ValueError('reference drift')
    ref = cf.read(args.ref,i,False)
    totals = Counter()
    for j,(_,parent,files,cases) in enumerate(cf.src.scan(work,repo,pin,ext,result)):
        q,_ = cases[0]
        row, = cf.capture(args.binary,files,[(q,{})],paths_only=True)
        native = [s['path'] for s in row['files']]
        index.refresh(files)
        source = currents.history(work,parent,files)
        examples,names = index.rank(q) if masked else [attribute(source,hits) for hits in index.rank(q)]
        gold = cases[0][1]
        if native:
            x,m = currents.design(q,source,row['files'],row['pairs'][0])
            a,b,y,total = next(ref)
            if (not np.array_equal(a,x) or not np.array_equal(b,m) or total!=len(gold)
                    or not np.array_equal(y,[p in gold for p in native])):
                raise ValueError(f'native drift on {i}')
        totals.update(score(native,examples,names,gold))
        if j%100==0:
            print('training',i,j,flush=True)
    if result[repo]!=cf.EXPECTED[repo] or next(ref,None) is not None:
        raise ValueError('input drift')
    if masked:
        totals = {k.replace("examples","calls").replace("names","definitions"):v for k,v in totals.items()}
    with dest.open('x') as f:
        json.dump(totals,f,sort_keys=True)
    print('done',i,flush=True)


def aggregate(out):
    c = Counter()
    for i in PANEL:
        c.update(json.loads((out/str(i)).read_bytes()))
    if [c[k] for k in ('total','multi_total','complete','multi_complete')]!=[1922,661,1108,191]:
        raise ValueError('unexpected sample or control')
    print(json.dumps(c,indent=2,sort_keys=True))


if __name__=='__main__':
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('out',type=Path)
    p.add_argument('--bare',type=Path)
    p.add_argument('--binary',type=Path)
    p.add_argument('--ref',type=Path)
    p.add_argument('--indices',nargs='+',type=int,choices=PANEL)
    p.add_argument('--masked',action='store_true')
    args = p.parse_args()
    if args.indices:
        if os.getenv('NATIVE')!='1':
            p.error('requires NATIVE=1')
        args.binary = args.binary.resolve(strict=True)
        cf.src.check()
        for i in args.indices:
            extract(args,i,args.masked)
    else:
        aggregate(args.out)
