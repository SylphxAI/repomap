"""Local inverse search channel. Only current source and prior subjects+paths."""
from collections import Counter
from math import log,sqrt
import re

import numpy as np
from scipy.sparse import csr_matrix

from intent import words


def matrix(rows,width):
    indptr,indices,data = [0],[],[]
    for row in rows:
        indices.extend(row.keys())
        data.extend(row.values())
        indptr.append(len(indices))
    return csr_matrix((np.array(data,dtype=float),indices,indptr),shape=(len(indptr)-1,width))


def channel(files,records):
    names = sorted(files)
    ids = {p:i for i,p in enumerate(names)}
    docs=[]
    vocab={}
    for age,(q,paths) in enumerate(records):
        if not 1<=len(paths)<=12:
            continue
        terms = sorted(words(q))
        if len(terms)>=3:
            docs.append(({vocab.setdefault(t,len(vocab)):1. for t in terms},
                         {ids[p]:1./len(paths) for p in sorted(paths)},1/sqrt(1+age/500)))
    n=len(names)
    if n==0 or len(docs)<24:
        return None
    # Skip token types absent across all subjects. Limit source scan per file.
    tok = re.compile('[a-zA-Z]{3,48}')
    split = re.compile('[a-z][A-Z]')
    lookup = {}
    def counts(name):
        c=Counter()
        for w in tok.findall(files[name][:256000].decode(errors='replace')):
            if w not in lookup:
                terms=sorted(words(w)) if split.search(w) else [w.lower()]
                lookup[w]=[vocab[t] for t in terms if t in vocab]
            c.update(lookup[w])
        c.update({vocab[t]:4 for t in words(name) if t in vocab})
        return c
    x=matrix(map(counts,names),len(vocab))
    lengths=np.ravel(x.sum(1))
    norm=.5 + .5*lengths/max(1,lengths.mean())
    x.data = 2*x.data/(x.data+np.repeat(norm,np.diff(x.indptr)))
    x=x.multiply(np.log((n+1)/(x.getnnz(axis=0)+.5))).tocsr()
    m=len(docs)
    # Each pseudo-query contributes normalized mass to its best search witnesses.
    q=matrix((d[0] for d in docs),len(vocab))
    y=matrix((d[1] for d in docs),n)
    scores=(q@x.T).tocsr()
    def estimated():
        for j in range(m):
            a,b=scores.indptr[j:j+2]
            values=scores.data[a:b]
            paths=scores.indices[a:b]
            best=np.lexsort((paths,-values))[:16]
            weights=values[best]**2/(2+np.arange(len(best)))
            if len(best) and weights.sum()>0:
                yield dict(zip(paths[best],weights/weights.sum()))
            else:
                yield {}
    z=matrix(estimated(),n)
    age=np.array([d[2] for d in docs])
    # Prediction head: observed and expected path mass, one per pseudo-query.
    return names,ids,z,y,age


def predict(model,paths):
    if model is None or not paths:
        return {},[]
    names,ids,z,y,age=model
    anchors=np.zeros(len(names))
    for rank,p in enumerate(paths[:10]):
        anchors[ids[p]]=2/(rank+2)
    # A previous change can be relevant if the current winners either
    # described it OR were actually changed. Do not copy the query text.
    weight=age*(.12+3*(z@anchors)+2*(y@anchors))
    observed=y.T@weight
    expected=z.T@weight
    residual=np.log((observed+1.5)/(expected+1.5))
    # Rank candidate corrections by signed excess mass standardized by volume.
    lift=(observed-expected)/np.sqrt(observed+expected+1)
    challengers=[names[i] for i in np.argsort(-lift,kind='stable') if lift[i]>0]
    return {p:float(residual[i]) for i,p in enumerate(names)},challengers


def combine(paths,residual,challengers):
    score={p:-log(2+i)+.65*residual.get(p,0.) for i,p in enumerate(paths)}
    for i,p in enumerate(challengers[:10]):
        if p not in score:
            score[p]=-log(18+i)+.65*residual[p]
    return sorted(score,key=lambda p:-score[p])
