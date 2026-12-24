"""Project-anonymous companion search. Only pre-change paths, source, query at inference."""

from collections import Counter
from math import log, log1p, sqrt
import re

import numpy as np

_ID = re.compile(rb'[a-zA-Z_][a-zA-Z_0-9]{2,79}')
_DEF = re.compile(rb'\b(?:fn|def|func|type|function|class|enum|trait|struct|interface|const|module|var|let|pub)\s+([a-zA-Z_][a-zA-Z_0-9]{2,79})')
_TEST = re.compile(r'(^|[./_\-])(tests?|specs?|fixtures?|testing|__tests__)(?:$|[./_\-])|(?:Test|Tests|Spec)\.', re.ASCII)


def parts(data):
    split = re.sub(rb'([a-z])([A-Z])', rb'\1 \2', data)
    return set(re.findall(rb'[a-z]{3,48}', split.lower()))


def words(s):
    return {k.lower() for k in _ID.findall(s)} | parts(s)


def unit(a):
    return len(a) or 1


class Doc:
    def __init__(self, path, data):
        name = path.encode()
        base, _, suffix = name.rpartition(b'.')
        self.key = base.split(b'/')
        self.stem = self.key[-1].lower()
        self.suffix = suffix.lower()
        self.test = bool(_TEST.search(path))
        self.names = words(base)
        self.leaf = words(self.stem) - {b'test', b'tests', b'spec', b'specs'}
        self.body = data
        self.length = log1p(len(data))
        sample = data[:262144]
        self.freq = Counter(k.lower() for k in _ID.findall(sample))
        self.terms = set(self.freq)
        self.defs = {k.lower() for k in _DEF.findall(sample)}


def strength(matched, idf):
    return max((idf[t] for t in matched), default=0.)


def common(a,b):
    k = 0
    for x,y in zip(a,b):
        if x != y:
            break
        k += 1
    return k


class Index:
    """Keep the frequency table exact across snapshots; evict dead paths."""
    def __init__(self):
        self.docs = {}
        self.df = Counter()

    def refresh(self, files):
        for p, d in list(self.docs.items()):
            if files.get(p) is not d.body:
                self.df.subtract(d.terms)
                del self.docs[p]
        for p, data in files.items():
            if p not in self.docs and b'\0' not in data:
                doc = self.docs[p] = Doc(p,data)
                self.df.update(doc.terms)
        # Suppress deleted words to bound memory without recomputing the df.
        if len(self.df)>250000:
            self.df += Counter()
        self.paths = sorted(self.docs)
        self.idf = {}

    def weight(self, term):
        hit = self.idf.get(term)
        if hit is None:
            hit = self.idf[term] = log((1+len(self.paths))/(.5+self.df[term]))
        return hit

    def query(self, text):
        raw = text[:4096].encode()
        # Bound work on long queries: keep at most 32 distinct in-corpus terms,
        # favoring rare heading terms over the body of a report.
        topic = words(raw.split(b'\n')[0])
        keys = sorted(k for k in words(raw) if self.df[k])
        self.q = set(sorted(keys,key=lambda k:-(1+(k in topic))*self.weight(k))[:32])
        self.qf = {}
        for p in self.paths:
            d = self.docs[p]
            match = d.terms & self.q
            score = sum(self.weight(k)*d.freq[k]/(d.freq[k]+1) for k in sorted(match))
            self.qf[p] = (len(match), strength(match,self.idf), score,
                          len(d.names & self.q), len(d.defs & self.q))

    def pool(self, anchor, excluded=frozenset()):
        a = self.docs[anchor]
        links, relevant = {}, {}
        for p in self.paths:
            if p == anchor or p in excluded:
                continue
            b = self.docs[p]
            shared = a.terms & b.terms
            links[p] = (len(shared)/sqrt(unit(a.terms)*unit(b.terms))
                        + .2*(a.stem in b.terms)+.2*(b.stem in a.terms)
                        + .2*bool(a.leaf & b.leaf)+.1*(a.key[:-1]==b.key[:-1]))
            f = self.qf[p]
            relevant[p] = f[2]/sqrt(1+b.length)+f[3]+f[4]
        # 32 from each. Extend the union with structural neighbors on overlap.
        near = sorted(links,key=links.get,reverse=True)
        matched = sorted(relevant,key=relevant.get,reverse=True)
        return list(dict.fromkeys(matched[:32]+near[:64]))[:64]

    def features(self, anchor, paths):
        rows = []
        a = self.docs[anchor]
        for p in paths:
            b = self.docs[p]
            prefix = common(a.key[:-1],b.key[:-1])
            shared = a.terms & b.terms
            defs = (a.terms & b.defs) | (a.defs & b.terms)
            types = shared & self.q
            # Only compute weights for needed intersections (typically small).
            mass, peak, reps, rare = 0., 0., 0., 0
            for k in sorted(shared):
                w = self.weight(k)
                mass += w*w
                peak = max(peak,w)
                reps += w*min(8,a.freq[k],b.freq[k])
                rare += self.df[k]<=4
            rows.append([
                a.test, b.test, a.test==b.test, a.suffix==b.suffix,
                a.length, b.length, a.length-b.length, len(a.key), len(b.key),
                prefix, len(a.key)+len(b.key)-2*prefix, a.key[:-1]==b.key[:-1],
                common(a.key[::-1],b.key[::-1]), a.stem==b.stem,
                len(a.names & b.names), len(a.leaf & b.leaf), a.leaf==b.leaf,
                len(a.leaf & b.terms), len(b.leaf & a.terms),
                len(a.names & b.terms), len(b.names & a.terms),
                a.stem in b.terms, b.stem in a.terms,
                log1p(a.freq[b.stem]), log1p(b.freq[a.stem]),
                log1p(len(a.terms)), log1p(len(b.terms)),
                log1p(len(shared)), len(shared)/unit(a.terms), len(shared)/unit(b.terms),
                log1p(mass), peak, log1p(reps), log1p(rare), mass/(1+len(shared)),
                log1p(len(a.defs)), log1p(len(b.defs)), len(defs),
                len(a.defs & b.defs), strength(shared & defs,self.idf),
                len(a.defs & b.terms)/unit(a.defs), len(b.defs & a.terms)/unit(b.defs),
                *self.qf[anchor], *self.qf[p], len(types), strength(types,self.idf),
                len(types & defs), len(self.q & b.terms - a.terms),
            ])
        return np.asarray(rows,dtype=np.float32)

    def examples(self, cases, rng):
        for query, paths in cases:
            self.query(query)
            # Equal chance for each path to be a seed, no leading-path preference.
            for anchor in rng.sample(list(paths),min(2,len(paths))):
                others = set(paths)-{anchor}
                slate = list(dict.fromkeys(sorted(others)+self.pool(anchor)))[:64]
                y = np.array([p in others for p in slate])
                if not y.all():
                    yield self.features(anchor,slate), y

    def predict(self, model, base, query, excluded):
        """Interpolate rank prior and conditional companion mass, protecting top five."""
        ctl = base[:10]
        if len(ctl)<=5:
            return list(ctl), []
        self.query(query)
        seeds = [p for p in ctl[:5] if p in self.docs]
        if not seeds:
            return list(ctl), []
        rank = {p:1/(1+i)**1.25 for i,p in enumerate(base)}
        z = sum(rank.values())
        votes = {p:.7*v/z for p,v in rank.items()}
        norm = sum(rank[p] for p in seeds)
        for p in seeds:
            pool = self.pool(p,excluded)
            slate = list(dict.fromkeys([s for s in base if s!=p and s in self.docs]+pool))
            if not slate:
                continue
            f = model.logits(self.features(p,slate))
            exp = np.exp((f-f.max())/1.2)
            for i,s in enumerate(slate):
                votes[s] = votes.get(s,0.)+.3*rank[p]/norm*float(exp[i]/exp.sum())
        order = sorted(votes,key=votes.get,reverse=True)
        extras = [s for s in order if s not in ctl][:10]
        keep = set(ctl[:5])
        for s in order:
            if len(keep)==len(ctl):
                break
            if s in ctl or s in extras[:3]:
                keep.add(s)
        return [s for s in ctl+extras if s in keep], extras
