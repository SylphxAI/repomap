"""Development only: file activities and pair affinities on a native slate."""
from functools import partial
from math import sqrt

import numpy as np
import intent
import training
from python_dev.panel import SENSITIVE

LEADS = 8


def history(work, base, paths):
    return intent.build((s, p) for s, p in intent.records(partial(training.git, work),base,paths)
                        if not training.EXCLUDED.search(s) and not SENSITIVE.search(s))


def signals(source, query, paths):
    docs, idf, touches = source
    heading = intent.words(query.split('\n')[0])
    terms = intent.words(query[:8192])
    positions = {p:i for i,p in enumerate(paths)}
    n, k = len(paths), min(LEADS,len(paths))
    count = np.zeros((n, k))
    affinity = np.zeros((n,k,4))
    stats = np.zeros((n,12))
    for bag,names,age in docs:
        members = [positions[p] for p in names if p in positions]
        if not members:
            continue
        hit = sorted(bag & terms)
        title = sum(idf[t] for t in hit if t in heading)
        mass = sum(idf[t] for t in hit)
        match = (.3*mass+.7*title)**2/((len(bag)+4)*sqrt(len(names)))
        decay = 1/(1+age/100)
        for i in members:
            s = stats[i]
            s[0] += 1
            s[1] += 1/len(names)
            s[2] += decay
            s[3] = max(s[3], decay)
            s[4] += age<100
            s[5] += len(names)==1
            s[6] += match
            s[7] += match*decay
            s[8] = max(s[8], match)
            s[9] = max(s[9], title)
            s[10] = max(s[10], mass)
            s[11] += bool(hit)
            for j in members:
                if j>=k or i==j:
                    continue
                count[i,j] += 1
                a = affinity[i,j]
                a[0] += 1/(len(names)-1)
                a[1] += decay
                a[2] = max(a[2],decay)
                a[3] += match
    c = stats[:,0:1]
    if any(touches[p]!=c[i,0] for i,p in enumerate(paths)):
        raise ValueError('bad activity')
    stats = np.column_stack([stats,stats[:,6:8]/np.sqrt(c+1),c/(len(docs)+1),np.full(n,len(docs))])
    denom = np.sqrt((1+c)*(1+c[:k].T))
    pairs = np.dstack((affinity,count,count/denom,count/(c+1),count/(1+c[:k].T),
                       count*(len(docs)+1)/(denom**2)))
    return stats,pairs


def design(query, source, slate, links):
    paths = [f['path'] for f in slate]
    n,k = len(paths),min(LEADS,len(paths))
    if len(set(paths))!=n or n==0:
        raise ValueError('need nonempty slate of distinct paths')
    base = np.array([f['x'] for f in slate])
    if base.shape!=(n,53) or not np.isfinite(base).all():
        raise ValueError('native feature drift')
    stats,coupling = signals(source,query,paths)
    code = np.zeros((n,k,4))
    for a,b,community,out,back,rare in links:
        if a<k:
            code[b,a] = [community,back,out,rare]
        if b<k:
            code[a,b] = [community,out,back,rare]
    pairs = np.concatenate([coupling,code],axis=2)
    measured = np.column_stack([base,stats])
    x = np.column_stack([np.arange(n),measured,measured/(.001+np.max(abs(measured),axis=0)),
                         pairs[:,0],pairs.max(axis=1),pairs.sum(axis=1)])
    return x.astype(np.float32),pairs.astype(np.float32)


def static(x, matrix):
    """Negative control retaining native, static code and graph features only."""
    if x.shape[1]!=178 or matrix.shape[2]!=13 or len(x)!=len(matrix):
        raise ValueError('bad feature dimensions')
    return np.column_stack([x[:,:54],x[:,70:123],x[:,148:152],x[:,161:165],x[:,174:]]),matrix[:,:,9:]
