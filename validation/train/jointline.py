"""One prediction inside each of the native contexts; no gold in this module."""
from collections import Counter, defaultdict
from functools import partial
import re

import numpy as np
import footprint
import intent
import mosaic_features as mf
import mosaic_inputs
import training
from python_dev.panel import SENSITIVE

IDX = mf.FEATURES.index
NEAR = [IDX(k) for k in ('comment','blank','assignment','call','control','declaration',
                         'import','exit','width','rarity','precision','rare_mass')]
LOCAL = mf.F + 2*len(NEAR) + 10
CROSS, PAST = 9, 14
TOTAL = LOCAL + CROSS + PAST
WEIGHTS = tuple((IDX(k),w) for k,w in (('rare_mass',3),('whole_hits',1),('pair',1),
                ('quoted',1),('explicit_line',3),('subject_hit',.25),('precision',.25)))


def identifiers(line):
    return frozenset(re.findall(rb'[A-Za-z_][A-Za-z_0-9]{2,63}',line))


def history(work,base,files,paths,cache):
    rows = [{p:d for p,d in c.items() if p in paths}
            for s,c in intent.changesets(partial(training.git, work),base,files)
            if 1<=len(c)<=16 and not training.EXCLUDED.search(s) and not SENSITIVE.search(s)]
    todo = list(dict.fromkeys(pair for changes in rows for pair in changes.values()
                             if pair and pair not in cache))
    for pos in range(0,len(todo),64):
        batch = todo[pos:pos+64]
        keys = dict.fromkeys(oid for pair in batch for oid in pair)
        blobs = mosaic_inputs._sources(work,keys)
        source = {oid:footprint.lines(data) for oid,(data,_) in blobs.items()}
        for a,b in batch:
            if a not in source or b not in source:
                cache[a,b] = None
            else:
                added,removed = source[b]-source[a],source[a]-source[b]
                ids = frozenset().union(*(identifiers(s) for s in added|removed))
                cache[a,b] = added,ids
    return [{p:cache[pair] for p,pair in change.items() if pair and cache[pair]}
            for change in rows]


def joint(keys,info,history,query):
    # Match physical lines across *different* files, never padding or repeated slots.
    uses = defaultdict(list)
    terms = identifiers(query[:8192].encode())
    for key in keys:
        for t in info[key][1]:
            uses[t].append(key)
    events = defaultdict(list)
    for age,row in enumerate(history):
        common = set().union(*(ids & terms for _,ids in row.values()))
        for p,(added,ids) in row.items():
            events[p].append((1/(1+age/25),len(row)>1,len(common),added,ids))
    result = {}
    for p,i in keys:
        line,words,_,_,_ = info[p,i]
        x = np.zeros(CROSS+PAST,dtype=np.float32)
        others = Counter()
        for term in sorted(words):
            hits = [k for k in uses[term] if k[0]!=p]
            if not hits:
                continue
            others.update(hits)
            x[0] += 1
            x[1] += term in terms
            x[2] += 1/len(uses[term])
            for key in hits:
                text,_,score,near,slot = info[key]
                x[3] = max(x[3],text==line)
                x[4] = max(x[4],score)
                x[5] = max(x[5],near)
                x[6] = max(x[6],1/(slot+1))
        x[7] = len({k[0] for k in others})
        x[8] = max(others.values(),default=0)
        z = x[CROSS:]
        neighbors = {info[k][0] for k in ((p,i-1),(p,i+1)) if k in info}
        for recent,multi,hit,added,ids in events[p]:
            n = len(words & ids)
            own = line in added
            adjacent = not neighbors.isdisjoint(added)
            if own:
                z[0] += 1
                z[1] = max(z[1],recent)
                z[2] += multi
                z[3] = max(z[3],hit)
                z[4] += adjacent
            if adjacent:
                z[5] += 1
                z[6] = max(z[6],recent)
            if n:
                z[7] += 1
                z[8] = max(z[8],n)
                z[9] = max(z[9],n/len(words))
                z[10] = max(z[10],n/(1+len(ids)))
                z[11] = max(z[11],recent)
                z[12] += multi
                z[13] = max(z[13],hit)
        result[p,i] = x
    return result


def encode(files,raw,query,changes):
    inputs,info,slots = {},{},[]
    for slot,h in enumerate(raw):
        p = h['path']
        if p not in inputs:
            data = files[p]
            f = mf.encode(query,p,data)
            score = sum(f[:,i]*w for i,w in WEIGHTS)
            inputs[p] = f,score,data.split(b'\n')
        f,score,lines = inputs[p]
        left,right = h['start']-1,min(len(f),h['end'])
        if not 0<=left<right:
            raise ValueError('bad source interval')
        group = []
        for i in range(left,right):
            if (p,i) not in info:
                text = lines[i].strip()
                info[p,i] = (text,identifiers(text[:512]),score[i],score[max(0,i-2):i+3].max(),slot)
            group.append((p,i))
        slots.append(group)
    across = joint(info.keys(),info,changes,query)
    out = np.zeros((sum(map(len,slots)),TOTAL),np.float32)
    ptr = 0
    for slot,group in enumerate(slots):
        p = group[0][0]
        f,score,_ = inputs[p]
        s = score[group[0][1]:group[-1][1]+1]
        order = np.argsort(-s,kind='stable').argsort()
        for j,key in enumerate(group):
            i = key[1]
            x = out[ptr]
            ptr += 1
            x[:mf.F] = f[i]
            if i:
                x[mf.F:mf.F+len(NEAR)] = f[i-1,NEAR]
            if i+1<len(f):
                x[mf.F+len(NEAR):LOCAL-10] = f[i+1,NEAR]
            x[LOCAL-10:LOCAL] = (slot,j,len(s)-j-1,len(s),j/max(1,len(s)-1),
                                  s[j],s.max(),order[j],s.max()-s[j],s.mean())
            x[LOCAL:] = across[key]
    return slots,out


def project(groups,scores):
    taken = set()
    result = []
    pos = 0
    for group in groups:
        region = scores[pos:pos+len(group)]
        pos += len(group)
        if not len(region) or not np.isfinite(region).all():
            raise ValueError('bad scores')
        pick = max(range(len(group)),key=lambda i:(group[i] not in taken,region[i]))
        key = group[pick]
        taken.add(key)
        path,i = key
        result.append(dict(path=path,start=i+1,end=i+1))
    if pos!=len(scores):
        raise ValueError('bad slot count')
    return result
