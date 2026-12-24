"""Edit-direction diagnostic. No native retrieval, labels or paths in the encoders."""
from collections import Counter, defaultdict
from functools import lru_cache
from hashlib import sha256
from math import log, sqrt
import re
from zlib import crc32

import numpy as np

from views import _parts, _query


@lru_cache(maxsize=131072)
def fid(text):
    return crc32(text.encode()) % 65536


def query(q):
    _,groups,_ = _query(q)
    terms = Counter()
    features = []
    role = ''
    for i, line in enumerate(q.strip().splitlines()):
        if re.search(r'\b(actual|observed|instead|currently|fails?)\b',line,re.I):
            role = '-'
        elif re.search(r'\b(expected|should|wish|want|ideally)\b',line,re.I):
            role = '+'
        prev = ''
        for word in re.findall(r'\w{2,}',line):
            raw = word.lower()
            features.append(fid('q'+role+raw))
            if prev:
                features.append(fid('b'+prev+' '+raw))
            prev = raw
            for t in _parts(word):
                terms[t] += 1
                if terms[t]<=3:
                    features.extend([fid(t)] * (3 if i==0 else 1))
            if len(features)>=768:
                break
        if len(features)>=768:
            break
    weights = {t:(1+int(t in groups['title'])+0.7*int(t in groups['marked'] or t in groups['code']))
               *sqrt(min(3,n)) for t,n in terms.items()}
    return features or [fid('q')], weights


TOKEN = re.compile(r'\w+|[!=<>|&+\-]{2}|\S')
KEY = set('''if elif else case switch for let null return try catch except raise throw break true false
none default def new class static function func fn struct import from match while in is and or not'''.split())


@lru_cache(maxsize=65536)
def _line(b):
    line = b.decode(errors='replace')
    pieces = []
    shape = []
    for t in TOKEN.findall(line.strip())[:60]:
        if t.isidentifier():
            pieces.extend(_parts(t))
            t = t.lower() if t.lower() in KEY else '@'
        elif t.isdigit():
            t = '0'
        shape.append(t)
    indent = min(6,len(line)-len(line.lstrip()))
    return pieces,[fid('i'+str(indent))]+[fid('s'+' '.join(shape[i:i+3])) for i in range(len(shape))]


def lines(data):
    raw = data.split(b'\n')
    return [_line(b[:320]) for b in raw[:len(raw)-int(raw[-1]==b'')]]


def window(doc,i):
    terms,shape = [],[]
    for words,syntax in doc[i:i+8]:
        terms.extend(words)
        shape.extend(syntax)
    features = [fid(t) for t in terms[:96]] + shape[:96]
    return features or [fid('s')],frozenset(terms)


def windows(doc):
    for i in range(0,max(1,len(doc)-4),4):
        yield i,window(doc,i)


def train_rows(q, old, new, hunks):
    # Use same-file hard negatives to force decisions beyond path/topic identity.
    positive = [(a,n,b,m) for a,n,b,m in hunks if 1<=min(n,m) and max(n,m)<=8]
    if not positive or len(hunks)>64:
        return
    before, after = lines(old),lines(new)
    features,weights = query(q)
    forbidden = set()
    for a,n,_,_ in hunks:
        forbidden.update(range(a-7,a+max(1,n)))
    clean = [(i,f,t) for i,(f,t) in windows(before) if i not in forbidden and t]
    if len(clean)<6:
        return
    for a,n,b,m in positive[:8]:
        pos,words = window(before,max(0,a-(8-n)//2))
        neg,_ = window(after,max(0,b-(8-m)//2))
        if pos==neg:
            continue
        def affinity(item):
            i,_,terms = item
            return (sum(weights.get(t,0.) for t in sorted(terms))+len(terms & words))/sqrt(len(terms))
        close = sorted(clean,key=lambda item:abs(item[0]-a))[:2]
        local = {i for i,_,_ in close}
        distant = (row for row in clean if row[0] not in local)
        hard = sorted(distant,key=affinity,reverse=True)[:4]
        yield features,pos,neg,[f for i,f,t in close+hard]


def train(root):
    import direction_data, direction_model
    counts = Counter()
    pairs = []
    for long,q,_,old,new,hunks in direction_data.examples(root):
        key = 'report' if long else 'history'
        counts[key+'_files'] += 1
        for row in train_rows(q,old,new,hunks):
            counts[key+'_pairs'] += 1
            pairs.append(row)
    print('training',len(pairs),flush=True)
    return counts,[direction_model.fit(pairs,d) for d in (False,True)]


class Cache:
    """Share duplicate blobs across snapshots within one project, bounded by windows."""
    def __init__(self, models):
        self.models = models
        self.blobs = {}
        self.size = 0

    def get(self,data):
        key = sha256(data).digest()
        if key not in self.blobs:
            features,terms = zip(*(w for i,w in windows(lines(data))))
            names = defaultdict(list)
            for i,words in enumerate(terms):
                for t in words:
                    names[t].append(i)
            embeddings = np.stack([m.encode_code(features) for m in self.models])
            if self.size+len(features)>100000:
                self.blobs.clear()
                self.size = 0
            self.size += len(features)
            self.blobs[key] = dict(names),embeddings
        return self.blobs[key]


def order(files, cache, requests):
    paths = sorted(files)
    docs = [cache.get(files[p]) for p in paths]
    df = Counter()
    for names,_ in docs:
        df.update(names.keys())
    vectors = np.concatenate([e for _,e in docs],axis=1)
    sizes = np.array([e.shape[1] for _,e in docs])
    offsets = sizes.cumsum()-sizes
    for q in requests:
        features,w = query(q)
        enc = np.stack([m.encode_query([features])[0] for m in cache.models])
        cosine = np.einsum('awc,ac->aw',vectors,enc)
        lex = np.zeros(vectors.shape[1],dtype=np.float32)
        weights = {t:v*log((len(paths)+1)/(df[t]+0.5)) for t,v in w.items() if df[t]}
        for offset,(names,_) in zip(offsets,docs,strict=True):
            for t in sorted(names.keys() & weights.keys()):
                lex[offset+np.asarray(names[t])] += weights[t]
        # Clip very large lexical outliers, then combine one SD of lexical with
        # half an SD of cosine evidence. Correct peak scores for file size.
        z = np.sqrt(lex)
        z = np.minimum((z-z.mean())/max(0.01,z.std()),6.0)
        scores = [z]
        for v in cosine:
            scores.append(z+0.5*(v-v.mean())/max(0.01,v.std()))
        peaks = np.maximum.reduceat(np.stack(scores),offsets,axis=1)-0.25*np.log(sizes)
        yield [[paths[i] for i in np.argsort(-a,kind='stable')] for a in peaks]


def combine(base,evidence):
    """Keep first three. Blend saturating ranks, without a closed candidate set."""
    score = Counter({p:1/(8+i) for i,p in enumerate(base)})
    for i,p in enumerate(evidence):
        score[p] += 0.75/(8+i)
    rest = [p for p in score if p not in base[:3]]
    return (base[:3]+sorted(rest,key=lambda p:-score[p]))[:10]
