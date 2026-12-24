"""Development only. Query signed term counts of edits in the reachable past."""
from collections import Counter
from functools import partial
from math import log, sqrt
import re

import numpy as np
import intent
import mosaic_inputs
from python_dev.panel import SENSITIVE
import training


def counts(data):
    # Count each token's whole and distinct camel parts once per occurrence.
    raw = Counter(re.findall(rb'[A-Za-z]{3,48}',data))
    out = Counter()
    for token,n in raw.items():
        for key in intent.words(token.decode('ascii')):
            out[key] += n
    return out


def difference(before,after):
    return frozenset(after-before),frozenset(before-after)


def refresh(work, missing, cache):
    # Store only *differences*, not full contents or frequencies. Batch reads
    # to limit peak memory even for large search spaces.
    missing = list(missing)
    for pos in range(0,len(missing),64):
        batch = missing[pos:pos+64]
        ids = dict.fromkeys(oid for pair in batch for oid in pair)
        blobs = mosaic_inputs._sources(work,ids)
        tokens = {oid:counts(data) for oid,(data,_) in blobs.items()}
        for a,b in batch:
            cache[a,b] = difference(tokens[a],tokens[b]) if a in tokens and b in tokens else None


def history(work,base,paths,cache):
    rows = [(s,c) for s,c in intent.changesets(partial(training.git, work),base,paths)
            if not training.EXCLUDED.search(s) and not SENSITIVE.search(s)]
    missing = dict.fromkeys(pair for s,c in rows if 1<=len(c)<=16
                            for pair in c.values() if pair and pair not in cache)
    refresh(work,missing,cache)
    return intent.build((s,set(c)) for s,c in rows), index(rows,cache)


def index(rows,cache):
    docs = []
    df = Counter()
    changes = Counter()
    for age,(_,c) in enumerate(rows):
        if not 1<=len(c)<=16:
            continue
        edits = {p:cache[pair] for p,pair in c.items() if pair and cache[pair] is not None}
        if not edits:
            continue
        bag = set()
        for added,removed in edits.values():
            bag.update(added,removed)
        docs.append((age,edits,bag))
        changes.update(edits.keys())
        df.update(bag)
    return docs,df,changes


def signals(source,query,paths):
    """Direct evidence, plus indirect support from a matching co-edit."""
    docs,df,changes = source
    heading = intent.words(query.partition('\n')[0])
    terms = heading | intent.words(query[:8192])
    idf = {k:log((len(docs)+1)/(df[k]+.5)) for k in terms}
    stats = {}
    leads = set(paths[:2])
    for age,edits,bag in docs:
        hit = terms & bag
        if not hit:
            continue
        decay = 1/(1+age/100)
        mass = sum(idf[k]*(1. if k in heading else .3) for k in sorted(hit))
        joint = mass**2 / ((len(bag)+4)*sqrt(len(edits)))
        for p,(added,removed) in edits.items():
            a,r = sorted(hit & added),sorted(hit & removed)
            head = sum(idf[t] for t in a+r if t in heading)
            plus = sum(idf[t] for t in a)
            minus = sum(idf[t] for t in r)
            weighted = .7*head+.3*(plus+minus)
            vote = weighted**2 / ((len(added)+len(removed)+4)*sqrt(len(edits)))
            if p not in stats:
                stats[p] = np.zeros(26)
            s = stats[p]
            s[0] += bool(a or r)
            s[1] += bool(head)
            s[2] += bool(a)
            s[3] += bool(r)
            s[4] += head
            s[5] += plus
            s[6] += minus
            s[7] = max(s[7],head)
            s[8] = max(s[8],plus)
            s[9] = max(s[9],minus)
            s[10] += vote
            s[11] += vote*decay
            s[12] = max(s[12],vote)
            s[13] = max(s[13],vote*decay)
            s[14] += joint
            s[15] += joint*decay
            s[16] = max(s[16],joint)
            s[17] += joint if not (a or r) else 0.
            if any(k!=p and k in edits for k in leads):
                s[18] += vote
                s[19] += joint
            if a or r:
                s[20] = max(s[20],decay)
            s[21] = max(s[21],decay)
    for p,s in stats.items():
        s[22:25] = s[[10,14,17]] / sqrt(changes[p]+1)
        s[25] = s[22]+.5*s[23]
    order = sorted(stats,key=lambda p:(-stats[p][25],p))
    pool = set(paths)
    outside = [p for p in order if p not in pool][:10]
    raw = np.stack([stats.get(p,np.zeros(26)) for p in paths])
    x = np.column_stack([raw,raw/(.001+raw.max(axis=0))])
    return x.astype(np.float32),outside
