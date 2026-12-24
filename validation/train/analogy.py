"""Transfer a query term across a gap in locally parallel implementations.

No learned state; first stage uses only native file order, source and query.
"""
from collections import Counter, defaultdict
from functools import lru_cache
from math import log, sqrt
import re

from views import _parts, _query


# Two-line keys generalize names, preserve keywords, punctuation and arity.
LEX = re.compile(rb'[A-Za-z0-9_]+|[^\s]')
WORDS = set(b'''if else elif try catch case def return throw switch continue break match
for in while class fn func function type enum import from package namespace new struct
true false null None void and or not const self this let var public private static'''.split())


@lru_cache(maxsize=16384)
def tokens(b):
    out = []
    names = set()
    for tok in LEX.findall(b):
        if tok in WORDS or not tok[0:1].isalnum() and tok[:1]!=b'_':
            out.append(tok)
        elif tok.isdigit():
            out.append(b'0')
        else:
            out.append(b'@')
            names.update(_parts(tok.decode()))
    return b' '.join(out), frozenset(names)


@lru_cache(maxsize=512)
def scan(data):
    out = []
    for no,raw in enumerate(data.split(b'\n'),1):
        s = raw.strip()
        if not s or s.startswith((b'//',b'#',b'/*',b'* ',b'-- ')):
            continue
        shape, names = tokens(s[:384])
        out.append((no,shape,names))
    return out


def flat(lines):
    return {t for _,_,terms in lines for t in terms}


def build(files):
    """Postings contain end indexes of adjacent shape pairs. O(total lines)."""
    index = defaultdict(list)
    freq = Counter()
    docs = {}
    for p,data in files.items():
        doc = scan(data)
        # Skip boilerplate keys too common to assert homology.
        for i in range(1,len(doc)):
            a,b = doc[i-1:i+1]
            if a[2] or b[2]:
                post = index[a[1],b[1]]
                if len(post)<=24:
                    post.append((p,i))
        path = tokens(p.rsplit('.',1)[0].encode()[-384:])[1]
        docs[p] = path, doc
        freq.update(flat(doc)|path)
    return docs,freq,{k:v for k,v in index.items() if 1<len(v)<=24}


def gaps(doc, index, donor, near):
    # Match bracketing anchors with at least one substantive name in common.
    # Group by receiver. No assumptions about aligned absolute positions.
    tracks = defaultdict(list)
    for i in range(1,len(doc)):
        for p,j in index.get((doc[i-1][1],doc[i][1]),()):
            if p==donor:
                continue
            hist = tracks[p]
            for k,l in reversed(hist[-16:]):
                if i-k>10:
                    break
                if i-k<2 or not (2<=j-l<=10) or (i-k==2 and j-l==2):
                    continue
                if near[i-1]>near[k+1]:
                    yield p,k,l,i,j
            hist.append((i,j))


def trim(left,right,k,l,i,j):
    """Ignore equal edges; an empty recipient edit is an insertion."""
    a,b,c,d=k+1,i-1,l+1,j-1
    while a<b and c<d and left[a][1:]==right[c][1:]:
        a+=1;c+=1
    while a<b and c<d and left[b-1][1:]==right[d-1][1:]:
        b-=1;d-=1
    return a,b,c,d


def predict(model, query, seeds):
    docs, freq, index = model
    counts,groups,_ = _query(query[:12000])
    weight = {w:(1+log((len(docs)+1)/(freq[w]+1))) *
              (1+.6*(w in groups['title'])+.4*(w in groups['marked'])+.2*log(n))
              for w,n in counts.items() if freq[w]}
    q = set(weight)
    if not q:
        return []
    def mass(words):
        return sum(weight[w] for w in sorted(words&q))
    result = {}
    for rank,donor in enumerate(seeds[:16]):
        donor_name,left = docs[donor]
        near = [0]
        for _,_,names in left:
            near.append(near[-1]+bool(names&q))
        if not near[-1]:
            continue
        for p,k,l,i,j in gaps(left,index,donor,near):
            name,right = docs[p]
            a,b,c,d=trim(left,right,k,l,i,j)
            if a==b:
                continue
            edit_terms = flat(left[a:b]) & q
            if not edit_terms:
                continue
            before = flat(right[c:d])
            absent = edit_terms-before
            if not absent:
                continue
            # Look on both sides of *this difference*, not all terms in a file.
            u=flat(left[k-1:k+1]+left[i-1:i+1])
            v=flat(right[l-1:l+1]+right[j-1:j+1])
            if not u&v:
                continue
            anchor = len(u&v)/sqrt(len(u)*len(v))
            entity = (flat(right[max(0,l-7):j+3])|name) - absent
            contrast = entity - (flat(left[max(0,k-7):i+3])|donor_name)
            # Source feature can be missing at a specific site, not necessarily
            # globally. Reward a distinct query role on the destination side.
            score = mass(absent) * (1+sqrt(mass(entity))+.7*sqrt(mass(contrast)))
            score *= (.2+anchor) / ((1+rank)**.35 * (1+.12*(b-a+d-c)))
            start,end = (right[c][0],right[d-1][0]) if c<d else (0,0)
            key = p,start,end
            result[key] = max(score,result.get(key,0))
    return sorted(result,key=lambda t:(-result[t],t))


def select(paths, evidence):
    refs = list(dict.fromkeys(p for p,_,_ in evidence))
    keep = paths[:10]
    # Challenge a single tail slot. Protect any native paths corroborated.
    pool = [p for p in refs if p not in keep]
    if pool and pool[0] in refs[:4]:
        if len(keep)<10:
            keep.append(pool[0])
        elif keep[-1] not in refs[:4]:
            keep[-1]=pool[0]
    return keep, pool
