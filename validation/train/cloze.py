"""Local masked-call predictor. All data are from supplied snapshot bytes."""
from collections import Counter, defaultdict
from heapq import nlargest
from math import fsum, log
import re

from tissue import CALL, DEFINITION, FIELD, TEST, expanded

METHOD = re.compile(rb'\b([A-Za-z][A-Za-z0-9_]{1,63})\s*\([^;{}()]{0,192}\)\s*(?:const\s*)?\{')
MOD = re.compile(rb'\b(?:public|private|internal|protected|static|abstract|override|virtual|final)\s+(?:[a-zA-Z0-9_.<>:,?\[\]]+\s+){0,6}([A-Za-z][A-Za-z0-9_]{1,63})\s*\(')
STOP = set(b'if else for while switch catch when return match assert using do with typeof sizeof delete throw await'.split())


def definitions(line):
    return {t for rx in (DEFINITION, METHOD, MOD) for t in rx.findall(line) if t.lower() not in STOP}


def parse(raw):
    lines = raw[:196608].splitlines()
    if b'\0' in raw[:196608]:
        return (), {}
    contexts = list(map(expanded,lines))
    rows = []
    postings = defaultdict(list)
    for i,line in enumerate(lines):
        defs = definitions(line)
        names = defs | {t for t in CALL.findall(line) if t.lower() not in STOP}
        if names:
            around = set().union(*contexts[max(0,i-3):i+4])
            for name in sorted(names):
                bag = around - expanded(name)
                for term in bag:
                    postings[term].append(len(rows))
                rows.append((name.lower(),name in defs,len(bag)))
    return rows,dict(postings)


def votes(best,owners):
    files = defaultdict(list)
    for name,evidence in best.items():
        total = fsum(x/(2**j) for j,x in enumerate(nlargest(3,evidence.values())))
        for p in owners[name]:
            files[p].append(total/len(owners[name]))
    return sorted(files,key=lambda p:(-fsum(nlargest(3,files[p])),p))


class Calls:
    def __init__(self):
        self.cache = {}

    def refresh(self,files):
        old = self.cache
        self.cache = {}
        self.owners = defaultdict(set)
        self.df = Counter()
        for path,raw in files.items():
            if path in old and old[path][0]==raw:
                self.cache[path] = old[path]
            else:
                self.cache[path] = (raw,*parse(raw))
            _,rows,postings = self.cache[path]
            self.df.update(postings.keys())
            if not TEST.search(path):
                for name,isdef,_ in rows:
                    if isdef:
                        self.owners[name].add(path)

    def rank(self,text):
        data = text.encode()[:12000]
        query = expanded(data)
        extra = expanded(data.partition(b'\n')[0]) | expanded(b' '.join(CALL.findall(data)+FIELD.findall(data)))
        weights = {t:log((len(self.cache)+1)/(self.df[t]+0.5))*(1+(t in extra))
                   for t in sorted(query) if self.df[t]}
        best = [defaultdict(dict),defaultdict(dict)]
        for path,(_,rows,postings) in self.cache.items():
            matches = defaultdict(list)
            for t,w in weights.items():
                for k in postings.get(t,()):
                    matches[k].append(w)
            for k,terms in matches.items():
                if len(terms)<2:
                    continue
                name,isdef,size = rows[k]
                targets = self.owners.get(name)
                if (name in query or not targets or len(targets)>8 or
                        isdef!=(path in targets) or (isdef and TEST.search(path))):
                    continue
                d = best[int(isdef)][name]
                d[path] = max(d.get(path,0.), fsum(terms)**2/(16+size))
        return tuple(votes(b,self.owners) for b in best)
