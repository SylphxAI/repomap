"""Report matching in the pre-change tree. No project names or gold labels as features."""
from collections import Counter
from math import log1p, log, sqrt
import re

import numpy as np

from constellation import Doc, common, parts, unit

TOKEN = re.compile(rb'[a-zA-Z_]\w{1,63}')
CALL = re.compile(rb'\b([a-zA-Z_]\w{1,63})\s*\(')
QUOTED = re.compile(rb'`([^`\r\n]+)`')
DEF = re.compile(rb'\b(?:fn|def|func|type|function|class|enum|trait|struct|interface|const|module|var|let|pub|defp)\s+(?:\([^()\n]{1,60}\)\s+)?([a-zA-Z_]\w{1,63})')


def terms(text):
    return [t.lower() for t in TOKEN.findall(text)]


def expanded(text):
    return set(terms(text)) | parts(text)


class Report:
    def __init__(self, query):
        data = query.encode()[:12000]
        head = data.split(b'\n')[0][:400]
        self.heading = expanded(head)
        self.freq = Counter(terms(data))
        self.all = set(self.freq) | parts(data)
        self.ids = {t.lower() for t in TOKEN.findall(data)
                    if b'_' in t or any(48<=c<=57 for c in t) or re.search(rb'[a-z][A-Z]', t)}
        self.code = set(terms(b' '.join(QUOTED.findall(data)))) | self.ids
        self.calls = {t.lower() for t in CALL.findall(data)}
        self.original = set(TOKEN.findall(data))
        self.pairs = set()
        for line in data.splitlines():
            seq = terms(line)
            self.pairs.update(zip(seq,seq[1:]))


class Source(Doc):
    def __init__(self, path, data):
        super().__init__(path, data)
        sample = data[:262144]
        self.defs.update(x.lower() for x in DEF.findall(sample))
        self.freq = Counter(terms(sample))
        self.terms = set(self.freq)
        self.bag = parts(sample) | self.terms | self.names
        self.detail = None

    def windows(self):
        if self.detail is None:
            # Overlapping token windows (stride 48), preserving original spellings.
            seq = TOKEN.findall(self.body[:262144])
            self.detail = []
            for i in range(0,len(seq),48):
                win = seq[i:i+96]
                low = [k.lower() for k in win]
                self.detail.append((set(win),set(low),set(zip(low,low[1:]))))
        return self.detail


def concentrated(doc, q, weight):
    out = np.zeros(13)
    for exact, lower, pairs in doc.windows():
        keys = lower & q.all
        if not keys:
            continue
        seq = sorted(keys)
        mass = sum(weight(k) for k in seq)
        near = q.pairs & pairs
        out = np.maximum(out, [len(exact & q.original), len(keys), len(keys & q.heading),
                               len(keys & q.code), len(keys & q.calls), len(near), mass,
                               mass/sqrt(1+len(lower)), sum(weight(k)**2 for k in seq),
                               sum(weight(k) for k in seq if k in q.heading),
                               sum(weight(k) for k in seq if k in q.code),
                               sum(weight(a)+weight(b) for a,b in sorted(near)),
                               max((weight(a)+weight(b) for a,b in near),default=0)])
    return out


def evidence(matches, weight):
    vals = sorted(map(weight,matches))
    return [len(vals), sum(vals), vals[-1] if vals else 0., sum(v*v for v in vals)]


def relations(a, b, q, weight):
    shared = a.terms & b.terms
    links = (a.terms & b.defs) | (a.defs & b.terms)
    prefix = common(a.key[:-1],b.key[:-1])
    return [a.test, b.test, a.suffix==b.suffix,
            prefix, len(a.key)+len(b.key)-2*prefix, a.key[:-1]==b.key[:-1],
            common(a.key[::-1],b.key[::-1]), a.stem==b.stem,
            len(a.names & b.names), len(a.leaf & b.leaf),
            a.stem in b.terms, b.stem in a.terms,
            len(shared)/sqrt(unit(a.terms)*unit(b.terms)),
            *evidence(shared,weight),*evidence(links,weight),
            *evidence(shared & q.all,weight),*evidence((b.bag-a.bag)&q.all,weight)]


ANCHORS = 8
WIDTH = 96


class Index:
    def __init__(self):
        self.docs = {}
        self.df = Counter()
        self.hot = {}

    def refresh(self, files):
        for p, d in list(self.docs.items()):
            if files.get(p) is not d.body:
                self.df.subtract(d.bag)
                self.hot.pop(p,None)
                del self.docs[p]
        for p, data in files.items():
            if p not in self.docs and b'\0' not in data:
                d = self.docs[p] = Source(p,data)
                self.df.update(d.bag)
        self.idf = {}
        self.mean = sum(sum(d.freq.values()) for d in self.docs.values())/unit(self.docs)

    def weight(self, t):
        if t not in self.idf:
            self.idf[t] = log((len(self.docs)+1)/(.5+self.df[t]))
        return self.idf[t]

    def features(self, d, q):
        w = self.weight
        matches = q.all & d.bag
        length = sum(d.freq.values())/(1+self.mean)
        score = focus = 0.
        for k in sorted(matches):
            f = d.freq[k]+.3
            strength = w(k)*f/(f+.36+.84*length)
            score += strength*(1+log1p(q.freq[k]))
            focus += strength*((k in q.heading)+(k in q.code)+2*(k in q.calls)+(k in q.ids))
        name = q.all & d.names
        defs = q.all & d.defs
        title = q.heading & d.bag
        fields = [name, name & q.heading, q.all & d.leaf, defs, defs & q.calls, defs & q.heading,
                  matches, matches & d.terms, title, matches & q.ids, matches & q.code,
                  matches & q.calls]
        scores = [score,focus, sum(w(t) for t in sorted(name))+sum(w(t) for t in sorted(defs)),
                  sum(w(t) for t in sorted(title))/sqrt(1.+d.length)]
        values = [d.length, length, len(d.key), d.test, len(d.defs),len(d.bag),len(q.all),
                  len(matches)/unit(q.all),len(title)/unit(q.heading),d.stem in q.all,
                  d.stem in q.heading, d.stem in q.calls, *scores]
        for f in fields:
            values.extend(evidence(f,w))
        return values,scores

    def slate(self, text):
        q = Report(text)
        paths = sorted(self.docs)
        if not paths:
            raise ValueError('empty source')
        raw,scores = zip(*(self.features(self.docs[p],q) for p in paths))
        ranked = np.argsort(-np.array(scores),axis=0,kind='stable')
        ranks = np.argsort(ranked,axis=0)
        vote = (1/(6+ranks)).sum(axis=1)
        # Reserve most positions for consensus. Widen recall with each specialist.
        order = np.argsort(-vote,kind='stable').tolist()
        keep = list(dict.fromkeys(order[:48]+ranked[:24].ravel().tolist()+order))[:WIDTH]
        chosen = [paths[i] for i in keep]
        rows = []
        for i,p in zip(keep,chosen):
            d = self.docs[p]
            self.hot.pop(p,None)
            self.hot[p] = True
            if len(self.hot)>256:
                oldest = next(iter(self.hot))
                self.docs[oldest].detail = None
                del self.hot[oldest]
            rows.append([*raw[i],*ranks[i],vote[i],*concentrated(d,q,self.weight)])
        a = np.array(rows,dtype=np.float32)
        relative = a/(.01+a.max(axis=0))
        x = np.concatenate((a,relative),axis=1)
        matrix = np.array([[relations(self.docs[k],self.docs[p],q,self.weight)
                            for k in chosen[:ANCHORS]] for p in chosen],dtype=np.float32)
        return chosen,x,matrix
