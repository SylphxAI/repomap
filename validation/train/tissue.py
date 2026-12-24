"""Term-level interactions on pre-change code. No upstream or model execution."""
from collections import Counter
from math import log, log1p
import re

import numpy as np

TOKEN = re.compile(rb'[A-Za-z][A-Za-z0-9_]{1,63}')
CAMEL = re.compile(rb'[a-z][A-Z]')
PIECES = re.compile(rb'[a-z]{3,48}')
DEFINITION = re.compile(rb'(?:\b(?:fn|def|func|type|function|class|enum|trait|struct|interface|const|module|var|let|pub|defp)\s+(?:\([^()\n]{1,60}\)\s+)?)([A-Za-z][A-Za-z0-9_]{1,63})')
TEST = re.compile(r'(^|[./_\-])(tests?|specs?|fixtures?|testing|__tests__)(?:$|[./_\-])|(?:Test|Tests|Spec)\.',re.ASCII)
CODE = re.compile(rb'`([^`\r\n]+)`')
CALL = re.compile(rb'\b([A-Za-z][A-Za-z0-9_]{1,63})\s*\(')
FIELD = re.compile(rb'[.:]([A-Za-z][A-Za-z0-9_]{1,63})')
WORDS = 32
SLOTS = 64
NX = 28
ND = 9


def parts(t):
    return PIECES.findall(re.sub(rb'([a-z])([A-Z])', rb'\1 \2', t).lower())


def expanded(text):
    return {t.lower() for t in TOKEN.findall(text)} | set(parts(text))


class Source:
    def __init__(self,path,raw):
        self.raw = raw
        self.test = bool(TEST.search(path))
        self.depth = path.count('/')
        name = path.encode().rsplit(b'.',1)[0]
        leaf = name.rsplit(b'/',1)[-1]
        self.stem = leaf.lower()
        self.base = expanded(leaf)
        self.path = expanded(name)
        sample = raw[:196608]
        self.freq = Counter(t.lower() for t in TOKEN.findall(sample))
        self.n = sum(self.freq.values())
        self.bits = Counter(parts(sample))
        self.all = self.freq.keys() | self.bits.keys() | self.path
        self.defs = {t.lower() for t in DEFINITION.findall(sample)}
        self.declared = expanded(b' '.join(DEFINITION.findall(sample)))
        self.calls = Counter(t.lower() for t in CALL.findall(sample))
        self.fields = Counter(t.lower() for t in FIELD.findall(sample))


class Query:
    def __init__(self,text,df,n):
        raw = text.encode()[:12000]
        self.head = expanded(raw.split(b'\n')[0][:400])
        self.calls = set(t.lower() for t in CALL.findall(raw))
        self.fields = set(t.lower() for t in FIELD.findall(raw))
        self.quoted = expanded(b' '.join(CODE.findall(raw)))
        tokens = TOKEN.findall(raw)
        self.count = Counter(t.lower() for t in tokens)
        self.bits = Counter(parts(raw))
        self.ident = {t.lower() for t in tokens if CAMEL.search(t) or b'_' in t or re.search(rb'\d',t)}
        self.caps = {t.lower() for t in tokens if t[0]<97}
        pos = {}
        for i,t in enumerate(tokens):
            v = t.lower()
            if v in self.ident:
                for sub in parts(t):
                    pos.setdefault(sub,i)
            pos.setdefault(v,i)
        self.pos = pos
        self.vocab = {t for t in pos if df[t]>0}
        self.idf = {t:log((n+1)/(df[t]+.5)) for t in self.vocab}
        def weight(t):
            return self.idf[t]*(.65+.35*(t in self.count)+1.4*(t in self.head)+.65*(t in self.ident)
                               +.35*(t in self.quoted)+.35*log1p(self.count[t]))
        self.words = sorted(self.vocab,key=lambda t:(-weight(t),t))[:WORDS]
        self.weight = np.asarray(list(map(weight,self.words)))

    def describe(self,t):
        return [self.idf[t]/7.,log1p(self.count[t])/4.,log1p(self.bits[t])/4.,t in self.head,
                t in self.calls,t in self.fields,t in self.quoted,t in self.ident,t in self.caps,
                1/(1+self.pos[t]/30),len(t)/20]


def interactions(d,q):
    out = []
    for t in q.words:
        f,p = d.freq[t],d.bits[t]
        out.append([*q.describe(t),t in d.all,t in d.base,t in d.path,t==d.stem,
                    f>0,log1p(f)/6.,p>0,log1p(p)/6.,t in d.defs,t in d.declared,
                    log1p(d.calls[t])/5.,log1p(d.fields[t])/5.,f/(2+f+.0005*d.n),
                    p/(2+p+.0005*d.n),log1p(1000*f/(2+d.n))/6.,log1p(1000*p/(2+d.n))/6.,1])
    return out


def encode(data):
    return np.rint(255*np.clip(data,0.,1.)).astype(np.uint8)


class Index:
    def __init__(self):
        self.docs = {}
        self.df = Counter()

    def refresh(self,files):
        for p,d in list(self.docs.items()):
            if files.get(p) is not d.raw:
                self.df.subtract(d.all)
                del self.docs[p]
        for p,raw in files.items():
            if p not in self.docs and b'\0' not in raw:
                d = self.docs[p] = Source(p,raw)
                self.df.update(d.all)
        if len(self.df)>250000:
            self.df += Counter()

    def slate(self,text):
        q = Query(text,self.df,len(self.docs))
        paths = sorted(self.docs)
        score = np.zeros(len(paths))
        for i,p in enumerate(paths):
            d = self.docs[p]
            for t,w in zip(q.words,q.weight):
                if t not in d.all:
                    continue
                freq = max(d.freq[t],.5*d.bits[t])
                score[i] += w*(freq/(.8+freq+.00035*d.n)+.8*(t in d.base)+.25*(t in d.path)+.5*(t in d.defs))
        order = np.argsort(-score,kind='stable')[:SLOTS]
        chosen = [paths[i] for i in order]
        m = np.zeros((SLOTS,WORDS,NX),np.uint8)
        x = np.zeros((SLOTS,ND),np.float32)
        for j,(p,i) in enumerate(zip(chosen,order)):
            d = self.docs[p]
            if q.words:
                m[j,:len(q.words)] = encode(interactions(d,q))
            x[j] = [1,d.test,log1p(d.n)/10,log1p(len(d.defs))/6,d.depth/8,
                    1/(1+j/6),score[i]/(.01+score[order[0]]),log1p(score[i])/6,log1p(len(paths))/9]
        return chosen,x,m
