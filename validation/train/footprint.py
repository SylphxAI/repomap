"""Anonymous evidence from the surviving parts of an ancestor change."""
from collections import Counter
from functools import partial, lru_cache
from math import log, sqrt
import re

import numpy as np
import intent
import training
import mosaic_inputs
from python_dev.panel import SENSITIVE

WIDTH = 24


def lines(raw):
    return {s for s in map(bytes.strip, raw.split(b'\n'))
            if 8 <= len(s) <= 512 and re.search(rb'[a-zA-Z]{3}',s)}


@lru_cache(maxsize=16000)
def terms(line):
    return frozenset(intent.words(line.decode('utf8','ignore')))


def differences(work,base,files,cache):
    rows = [c for s,c in intent.changesets(partial(training.git, work),base,files)
            if 1<=len(c)<=16 and not training.EXCLUDED.search(s) and not SENSITIVE.search(s)]
    todo = list(dict.fromkeys(pair for changes in rows for pair in changes.values()
                             if pair and pair not in cache))
    for pos in range(0,len(todo),64):
        batch = todo[pos:pos+64]
        keys = dict.fromkeys(oid for pair in batch for oid in pair)
        blobs = mosaic_inputs._sources(work,keys)
        source = {oid:lines(data) for oid,(data,_) in blobs.items()}
        for a,b in batch:
            cache[a,b] = source[b]-source[a] if a in source and b in source else set()
    return [{p:cache[pair] for p,pair in change.items() if pair and cache[pair]}
            for change in rows]


def exposures(rows,files,slots,known):
    """Assign repeats once. `known` caches current line membership per path."""
    seen = {}
    for age,row in enumerate(rows):
        if not row:
            continue
        history,live = {},{}
        for path,added in row.items():
            prior = seen.setdefault(path,set())
            novel = added-prior
            prior.update(novel)
            if novel:
                history[path] = novel
        if slots.isdisjoint(history):
            continue
        for path,added in history.items():
            data = files[path]
            if path not in known or data!=known[path][0]:
                known[path] = data,lines(data)
            kept = added & known[path][1]
            if kept:
                live[path] = kept
        yield age,live,history


def evidence(examples,query,paths):
    """Shared extraction, no future or post-change labels."""
    ask = intent.words(query[:8192])
    title = intent.words(query.split('\n')[0])
    freq = Counter()
    rows = []
    for age,parts in examples:
        if not parts:
            continue
        bag = {}
        for p,ls in parts.items():
            matched = set()
            best = count = 0
            for line in ls:
                hit = terms(line) & ask
                if hit:
                    best = max(best,len(hit))
                    matched.update(hit)
                    count += 1
            bag[p] = matched,best,count,len(ls)
        words = set().union(*(s[0] for s in bag.values()))
        freq.update(words)
        rows.append((age,bag,words))
    weight = {w:log((len(rows)+1)/n) for w,n in freq.items()}
    def mass(words):
        return sum(weight[w] for w in sorted(words))
    pos = {p:i for i,p in enumerate(paths)}
    out = np.zeros((len(paths),WIDTH),np.float64)
    for age,bag,words in rows:
        size = len(bag)
        total = sum(v[3] for v in bag.values())
        decay = 1/(1+age/100)
        rank = min((pos.get(p,100) for p in bag),default=100)
        combined = mass(words)+mass(words & title)
        signal = combined**2/sqrt(size*(total+4))
        for name,(own,best,hits,length) in bag.items():
            if name not in pos:
                continue
            r = out[pos[name]]
            extra = mass(words-own)
            local = mass(own)
            here = mass(own & title)
            transfer = signal*extra/(1+combined)
            link = int(pos[name]!=rank and rank<8)/(1+rank)
            r[:12] += (1,length,decay,hits,bool(own),local,here,signal,
                       transfer,link,link*signal,signal*decay)
            r[12:] = np.maximum(r[12:],(local,here,best,local/sqrt(length),combined,
                                        signal,extra,transfer,transfer*link,
                                        link*signal,signal*decay,local*extra))
    return out.astype(np.float32)


def design(rows,query,files,paths,known):
    both = list(exposures(rows,files,set(paths),known))
    return np.stack([evidence(((r[0],r[i]) for r in both),query,paths) for i in [1,2]])
