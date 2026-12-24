"""Training-only intervention: requery a frozen index on partial reports."""
import argparse
from hashlib import sha256
import json
from pathlib import Path
import re

import numpy as np
import currents_fit as cf

PROGRAM = re.compile(r'''[(){};`]|\w\.\w|\w\[|==|!=|=>|->|\w/\w|^\s{4}|^\t|^\$ ''')
VIEWS = 11
WIDTH = 12


def readings(text):
    title,_,body = text.partition('\n')
    kinds = [[],[]]
    inside = False
    for line in body.splitlines():
        fence = line.lstrip().startswith(('```','~~~'))
        kinds[int(not (inside or fence or PROGRAM.search(line)))].append(line)
        inside ^= fence
    out = [title.strip(),*('\n'.join(part).strip() for part in kinds)]
    spans = list(re.finditer(r'\S+',body))
    cuts = [(spans[i*len(spans)//4].start() if spans else 0) for i in range(4)]+[len(body)]
    for a,b in zip(cuts,cuts[1:]):
        out.extend([body[a:b].strip(), (title+'\n'+body[:a]+body[b:]).strip() if a<b else ''])
    return out


def design(paths,probes):
    n = len(paths)
    x = np.zeros((n,VIEWS,WIDTH),dtype=np.float32)
    if len(probes)!=VIEWS or n!=len(set(paths)):
        raise ValueError('bad views')
    ranks = np.arange(n)
    for k,probe in enumerate(probes):
        if probe is None:
            continue
        positions = {p:j for j,p in enumerate(probe)}
        if len(positions)!=len(probe) or len(probe)>100:
            raise ValueError('bad probe')
        pos = np.array([positions.get(p,100) for p in paths])
        x[:,k,0] = 1.
        x[:,k,1:4] = [len(probe)/100,len(set(paths[:10]) & set(probe[:10]))/10,
                      float(bool(probe) and probe[0]==paths[0])]
        x[:,k,4:] = np.stack([pos<100,pos==0,pos<3,pos<10,1/np.log2(2+pos),1/(1+pos),
                            (ranks-pos)/100,np.clip(np.log2((ranks+1)/(pos+1))/4,-1,1)],axis=1)
    return x


def collect(binary,files,query):
    views = readings(query)
    requests = list(dict.fromkeys([query]+[s for s in views if s]))
    rows = cf.capture(binary,files,[(s,{}) for s in requests],paths_only=True)
    orders = {s:[f['path'] for f in r['files']] for s,r in zip(requests,rows,strict=True)}
    return rows[0]['files'],[orders[s] if s else None for s in views]


def extract(args,i):
    repo,pin,ext = cf.PINS[i]
    work = args.bare/repo.replace('/','_')
    result = {}
    ref = args.ref/f'{i}.data'
    if sha256(ref.read_bytes()).hexdigest()!=json.loads(Path('lattice/screen.json').read_bytes())['digests'][str(i)]:
        raise ValueError('reference drift')
    dest = args.out/str(i)
    missed = rescued = 0
    with dest.open('xb') as f, ref.open('rb') as r:
        for j,(_,_,files,cases) in enumerate(cf.src.scan(work,repo,pin,ext,result)):
            (query,gold), = cases
            slate,probes = collect(args.binary,files,query)
            paths = [s['path'] for s in slate]
            if gold.keys()-set(paths):
                missed += 1
                rescued += not (gold.keys()-set(paths).union(*(p or () for p in probes)))
            if not paths:
                continue
            x,_,_,y = (np.load(r,allow_pickle=False) for _ in range(4))
            if (not np.array_equal(x[:,1:54],np.array([s['x'] for s in slate],np.float32))
                    or not np.array_equal(y,[int(p in gold) for p in paths]+[len(gold)])):
                raise ValueError('native drift')
            np.save(f,design(paths,probes),allow_pickle=False)
            if j%50==0:
                print(i,j,flush=True)
        if r.peek(1) or result[repo]!=cf.EXPECTED[repo]:
            raise ValueError('training drift')
    dest.with_suffix('.json').write_text(json.dumps(dict(absent=missed,reachable_in_union=rescued)))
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
