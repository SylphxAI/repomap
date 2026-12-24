"""Private pair token arrays for the supervised line alignment study."""
import argparse
from hashlib import sha256
import json
from pathlib import Path
import re

import numpy as np
from tokenizers import BertWordPieceTokenizer
import currents_fit as cf

DIGEST = {
    'config.json':'508e1f01aae55d73355cbdd82609be2f43ba5a0d3428837adbe56cf8391f8b39',
    'model.safetensors':'7fb69ad9f6866d8983183c930e33828f326470bf6ad8bbb2ad4ed957a92e9414',
    'vocab.txt':'07eced375cec144d27c900241f3e339478dec958f92fddbc551f295c992038a3',
}
LIMIT = 24
WIDTH = 144


def tokenizer(folder):
    if any(sha256((folder/name).read_bytes()).hexdigest()!=expected for name,expected in DIGEST.items()):
        raise ValueError('model drift')
    return BertWordPieceTokenizer(str(folder/'vocab.txt'))


def words(value):
    return re.sub(r'(?<=[a-z0-9])(?=[A-Z])',' ',value.replace('_',' '))


def terms(text):
    return set(re.findall('[a-z0-9]{3,}',text.lower()))


def normalize(text):
    return ' '.join(words(text).split())


def snippet(hit,source,query):
    lines = source.split(b'\n')
    lo = min(max(1,hit['start']),len(lines))
    hi = min(len(lines),max(lo,hit['end']),lo+127)
    def line(i):
        return normalize(lines[i-1][:512].decode('utf-8','replace'))
    focus = max(range(lo,hi+1),key=lambda i:len(query & terms(line(i))))
    return [(line(i),i) for i in range(max(1,focus-6),min(len(lines),focus+6)+1)],focus


def pair(tok,q,hit,source,query):
    path = tok.encode(normalize(hit['path'][-512:]),add_special_tokens=False).ids[-14:]
    lines,center = snippet(hit,source,query)
    parts = tok.encode_batch([s for s,_ in lines],add_special_tokens=False)
    before,rest = [],[]
    for (_,i),encoded in zip(lines,parts,strict=True):
        (before if i<center else rest).extend((piece,i) for piece in encoded.ids)
    n = min(len(before),max(28,75-len(rest)))
    tokens = (before[len(before)-n:]+rest)[:75]
    prefix = [101,*q,102]
    pos = len(prefix)+len(path)+1
    packed = [*prefix,*path,102,*(t for t,_ in tokens),102]
    data = np.zeros((3,WIDTH),dtype=np.int32)
    data[0,:len(packed)] = packed
    data[1,len(prefix):len(packed)] = 1
    data[2,pos:pos+len(tokens)] = [i for _,i in tokens]
    return data


def build(tok,text,files,hits):
    first = {}
    for h in hits:
        first.setdefault(h['path'],h)
    norm = normalize(text[:4096])
    q = tok.encode(norm,add_special_tokens=False).ids[:51]
    query = terms(norm)
    paths = list(first)[:LIMIT]
    return list(first),[pair(tok,q,first[p],files[p],query) for p in paths]


def label(paths,rows,gold):
    if len(rows)!=min(LIMIT,len(paths)):
        raise ValueError('short capture')
    if not rows:
        return None
    mat = np.stack(rows)
    for i,p in enumerate(paths[:LIMIT]):
        lines = mat[i,2]
        mark = (lines>0).astype(np.int32)
        for start,end in gold.get(p,()):
            if not 1<=start<=end:
                raise ValueError('bad interval')
            mark[(lines>=start) & (lines<=end)] = 2
        lines[:] = mark
    return mat.astype(np.uint16)


def extract(args,tok,i):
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
            q,g = cases[0]
            paths,rows = build(tok,q,files,row['raw'])
            if paths:
                x,_,y,total = next(reference)
                if len(paths)!=len(x) or len(g)!=total or not np.array_equal(y,[p in g for p in paths]):
                    raise ValueError('slate drift')
                np.save(f,label(paths,rows,g),allow_pickle=False)
            if j%100==0:
                print('training',i,j,flush=True)
    if result[repo]!=cf.EXPECTED[repo] or next(reference,None) is not None:
        raise ValueError('input drift')
    dest.rename(dest.with_suffix('.data'))
    print('done',i,flush=True)


if __name__=='__main__':
    import os
    if not os.getenv('WITNESS') or not os.getenv('NATIVE'):
        raise ValueError('need native and witness')
    p = argparse.ArgumentParser(description=__doc__)
    for name in ['bare','binary','model','ref','out']:
        p.add_argument(name,type=Path)
    p.add_argument('indices',nargs='+',type=int)
    args = p.parse_args()
    args.binary = args.binary.resolve(strict=True)
    cf.src.check()
    tok = tokenizer(args.model)
    for i in args.indices:
        extract(args,tok,i)
