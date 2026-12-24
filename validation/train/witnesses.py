"""Training-only opportunity test: report -> test example -> co-edited source."""
from collections import Counter
from math import log, sqrt
import re

from tissue import CALL, FIELD, TEST, TOKEN, expanded

ASSERT = re.compile(rb'\bassert\w*\b',re.I)


def features(line):
    out = expanded(line)
    out.update(b'('+t.lower() for t in CALL.findall(line))
    out.update(b'.'+t.lower() for t in FIELD.findall(line))
    ids = TOKEN.findall(line.lower())
    out.update(a+b' '+b for a,b in zip(ids,ids[1:]))
    return out


def passages(raw):
    lines = raw.split(b'\n')
    if lines[-1]==b'':
        lines.pop()
    tags = [bool(CALL.search(line) or ASSERT.search(line)) for line in lines]
    bags = [features(line) if tag else None for line,tag in zip(lines,tags)]
    for i in range(0,len(lines),6):
        if any(tags[i:i+12]):
            bag = set()
            for k in range(i,min(i+12,len(lines))):
                if bags[k] is None:
                    bags[k] = features(lines[k])
                bag.update(bags[k])
            yield bag
        if i+12>=len(lines):
            break


class Examples:
    def __init__(self,raw):
        self.raw = raw
        self.postings = {}
        self.sizes = []
        if len(raw)<=262144 and b'\0' not in raw:
            for j,bag in enumerate(passages(raw)):
                self.sizes.append(len(bag))
                for t in bag:
                    self.postings.setdefault(t,[]).append(j)

    def best(self,terms):
        scores = [0.]*len(self.sizes)
        for t,w in terms:
            for j in self.postings.get(t,()):
                scores[j] += w
        return max((s*s/(n+20) for s,n in zip(scores,self.sizes) if s),default=0.)


def strongest(scored):
    return sorted(((p,s) for p,s in scored if s>0), key=lambda x:(-x[1],x[0]))[:20]


class TestIndex:
    def __init__(self):
        self.tests = {}
        self.df = Counter()
        self.count = 0

    def refresh(self,files):
        for p,ex in list(self.tests.items()):
            if files.get(p) is not ex.raw:
                for t,v in ex.postings.items():
                    self.df[t] -= len(v)
                    if not self.df[t]:
                        del self.df[t]
                self.count -= len(ex.sizes)
                del self.tests[p]
        for p,raw in files.items():
            if p not in self.tests and TEST.search(p):
                ex = self.tests[p] = Examples(raw)
                for t,v in ex.postings.items():
                    self.df[t] += len(v)
                self.count += len(ex.sizes)

    def rank(self,text):
        raw = text.encode()[:12000]
        head = features(raw.split(b'\n',1)[0])
        query = set().union(*(features(line) for line in raw.split(b'\n')))
        def weights(df,n):
            return {t:log((1+n)/(.5+df[t]))*(1+(t in head))*(1+t.startswith((b'.',b'(')))
                    for t in sorted(query) if df[t]}
        terms = list(weights(self.df,self.count).items())
        content = strongest((p,d.best(terms)) for p,d in self.tests.items())
        paths = {p:expanded(p.encode()) for p in self.tests}
        freq = Counter(t for terms in paths.values() for t in terms)
        word = weights(freq,len(paths))
        names = strongest((p,sum(word[t] for t in sorted(bag & word.keys()))**2/(20+len(bag)))
                          for p,bag in paths.items())
        return content,names


def attribute(source,hits):
    docs,_,touches = source
    relevance = dict(hits)
    totals = Counter()
    for _,names,_ in docs:
        test = [p for p in names if p in relevance]
        if not test:
            continue
        impl = [p for p in names if not TEST.search(p)]
        for p in impl:
            for t in test:
                totals[p] += relevance[t]/(len(impl)*sqrt((touches[t]+1)*(touches[p]+1)))
    return sorted(totals,key=lambda p:(-totals[p],p))


def score(native,examples,names,labels):
    gold = set(labels)
    if not 1<=len(gold)<=8 or len(set(native))!=len(native):
        raise ValueError('bad paths')
    top = native[:10]
    base = gold.issubset(top)
    out = Counter(total=1,complete=int(base),pool=int(gold.issubset(native)))
    for arm,ranked in [('examples',examples),('names',names),('next',native[10:])]:
        offers = [p for p in ranked if p not in top][:10]
        for k in (2,5,10):
            out[f'{arm}_{k}_extra'] = int(not base and gold.issubset(top+offers[:k]))
            out[f'{arm}_{k}_beyond'] = int(not gold.issubset(native) and gold.issubset(top+offers[:k]))
        slots = min(len(offers),2)
        swapped = gold.issubset(top[:10-slots]+offers[:slots])
        out[arm+'_won'] = int(not base and swapped)
        out[arm+'_lost'] = int(base and not swapped)
        out[arm+'_swap'] = int(swapped)
        out[arm+'_any'] = int(bool(offers))
    if len(gold)>1:
        out.update({'multi_'+k:v for k,v in out.items()})
    return out
