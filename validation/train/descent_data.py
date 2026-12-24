"""Extract compressed directory trie topologies, Story training projects only."""
import argparse
from hashlib import sha256
import json
from pathlib import Path

import numpy as np
import currents_fit as cf


def trie(paths):
    """Returns parent IDs of leaves then internal nodes, root absent (ID -1)."""
    if not paths or len(set(paths))!=len(paths):
        raise ValueError('need distinct leaves')
    parent = [-2]*len(paths)
    root = {}
    for i,path in enumerate(paths):
        node = root
        for segment in path.split('/'):
            if not segment or segment in ('.','..') or not isinstance(node,dict):
                raise ValueError('bad path')
            node = node.setdefault(segment,{})
        node[None] = i
    todo = [(root,-1)]
    while todo:
        node,p = todo.pop()
        while len(node)==1 and None not in node:
            node = next(iter(node.values()))
        if None in node:
            if len(node)!=1:
                raise ValueError('file and directory conflict')
            parent[node[None]] = p
            continue
        for child in node.values():
            while len(child)==1 and None not in child:
                child = next(iter(child.values()))
            if None in child:
                todo.append((child,p))
            else:
                todo.append((child,len(parent)))
                parent.append(p)
    return np.asarray(parent,np.int16)


def extract(args,i):
    repo,pin,ext = cf.PINS[i]
    work = args.bare/repo.replace('/','_')
    result = {}
    dest = args.out/str(i)
    check = json.loads((cf.ROOT/'currents/screen.json').read_bytes())['digests'][str(i)]
    if sha256((args.ref/f'{i}.data').read_bytes()).hexdigest()!=check:
        raise ValueError('reference drift')
    reference = cf.read(args.ref,i,False)
    with dest.open('xb') as f:
        for j,(_,_,files,cases) in enumerate(cf.src.scan(work,repo,pin,ext,result)):
            row, = cf.capture(args.binary,files,cases,paths_only=True)
            paths = [s['path'] for s in row['files']]
            if paths:
                x,_,y,total = next(reference)
                _,g = cases[0]
                if len(paths)!=len(x) or len(g)!=total or not np.array_equal(y,[p in g for p in paths]):
                    raise ValueError('slate drift')
                np.save(f,trie(paths),allow_pickle=False)
            if j%100==0:
                print('training',i,j,flush=True)
    if result[repo]!=cf.EXPECTED[repo] or next(reference,None) is not None:
        raise ValueError('input drift')
    dest.rename(dest.with_suffix('.data'))
    print('done',i,flush=True)


if __name__=='__main__':
    p = argparse.ArgumentParser(description=__doc__)
    for name in ('bare','binary','ref','out'):
        p.add_argument(name,type=Path)
    p.add_argument('indices',nargs='+',type=int)
    args = p.parse_args()
    args.binary = args.binary.resolve(strict=True)
    cf.src.check()
    for i in args.indices:
        extract(args,i)
