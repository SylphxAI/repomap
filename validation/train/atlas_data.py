"""Private training matrices of issue-word matches on four-line patches."""
import argparse
import json
from hashlib import sha256
from pathlib import Path
import re

import numpy as np
import currents_fit as cf
from tissue import Index, Query, WORDS, NX, encode, interactions, expanded, TOKEN, DEFINITION

WIDTH = 4
BANDS = 24
SHAPE = 14
CHANNELS = 4
BIT = (np.uint32(1)<<np.arange(WORDS,dtype=np.uint32))
BRANCH = re.compile(rb'\b(?:if|for|switch|else|when|case|match|unless|while|then)\b')
EXIT = re.compile(rb'\b(?:throw|raise|except|catch|error|warn|assert|panic|fail|reject)\b',re.I)


class Source:
    def __init__(self,raw):
        self.raw = raw
        lines = raw[:262144].split(b'\n')
        if lines and not lines[-1]:
            lines.pop()
        rows = []
        by_term = {}
        for start in range(0,len(lines),WIDTH):
            part = lines[start:start+WIDTH]
            text = b'\n'.join(part)
            n = len(rows)
            names = {t.lower() for t in TOKEN.findall(text)}
            defs = expanded(b' '.join(DEFINITION.findall(text)))
            for t in expanded(text):
                by_term.setdefault(t,[]).append((n,t in names,t in defs))
            indent = [min(64,len(s)-len(s.lstrip())) for s in part if s.strip()] or [0]
            rows.append([1,start/len(lines),len(text)/256,len(names)/20,bool(defs),
                         min(indent)/24,max(indent)/24,bool(BRANCH.search(text)),bool(EXIT.search(text)),
                         b'return' in text,b'=' in text,b'(' in text, bool(re.search(rb'''["'`]''',text)),
                         any(s.lstrip().startswith((b'#',b'//',b'*')) for s in part)])
        self.shape = encode(np.array(rows).reshape(-1,SHAPE))
        self.post = by_term

    def select(self,q):
        n = len(self.shape)
        blocks = np.zeros((BANDS,CHANNELS),np.uint32)
        shape = np.zeros((BANDS,SHAPE),np.uint8)
        masks = np.zeros((n,CHANNELS),np.uint32)
        score = np.zeros(n)
        near = np.zeros(n)
        for bit,t,w in zip(BIT,q.words,q.weight):
            if t not in self.post:
                continue
            positions,plain,defs = np.asarray(self.post[t]).T
            masks[positions,0] |= bit
            masks[positions[plain>0],1] |= bit
            masks[positions[defs>0],2] |= bit
            score[positions] += w*(1.+.25*plain+.5*defs)
            window = np.zeros(n,bool)
            for shift in range(-3,4):
                window[np.clip(positions+shift,0,n-1)] = True
            near[window] += w
        pad = np.pad(masks[:,0],3)
        for j in range(7):
            masks[:,3] |= pad[j:j+n]
        order = np.argsort(-(score+.35*near),kind='stable')[:BANDS]
        blocks[:len(order)] = masks[order]
        shape[:len(order)] = self.shape[order]
        return blocks,shape,order


def label(order,ranges):
    out = np.zeros(BANDS,np.uint8)
    for first,last in ranges:
        if not 1<=first<=last:
            raise ValueError('bad interval')
        out[:len(order)] |= ((order*WIDTH+WIDTH>=first) & (order*WIDTH<last)).astype(np.uint8)
    return out


def extract(args,i):
    repo,pin,ext = cf.PINS[i]
    work = args.bare/repo.replace('/','_')
    result = {}
    index = Index()
    cache = {}
    ref = args.ref/f'{i}.data'
    if sha256(ref.read_bytes()).hexdigest()!=json.loads(Path('lattice/screen.json').read_bytes())['digests'][str(i)]:
        raise ValueError('reference drift')
    dest = args.out/str(i)
    with dest.open('xb') as f, ref.open('rb') as r:
        for j,(_,_,files,cases) in enumerate(cf.src.scan(work,repo,pin,ext,result)):
            row, = cf.capture(args.binary,files,cases,paths_only=True)
            if not row['files']:
                continue
            paths = [s['path'] for s in row['files']]
            x,_,z,y = (np.load(r,allow_pickle=False) for _ in range(4))
            query,gold = cases[0]
            if (not np.array_equal(x[:,1:54],np.array([s['x'] for s in row['files']],np.float32))
                    or not np.array_equal(y,[int(p in gold) for p in paths]+[len(gold)])):
                raise ValueError('native drift')
            index.refresh(files)
            q = Query(query,index.df,len(index.docs))
            cache = {p:d for p,d in cache.items() if files.get(p) is d.raw}
            rows = []
            for k,p in enumerate(paths):
                if p in index.docs and q.words:
                    if not np.array_equal(z[k,:len(q.words),:NX],encode(np.asarray(interactions(index.docs[p],q),dtype=np.float32))):
                        raise ValueError('term drift')
                if p not in cache:
                    cache[p] = Source(files[p])
                b,s,o = cache[p].select(q)
                rows.append((b,s,label(o,gold.get(p,()))))
            for a in zip(*rows):
                np.save(f,np.stack(a),allow_pickle=False)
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
