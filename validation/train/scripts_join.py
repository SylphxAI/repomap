"""Can a common two-edit script even propose enough repairs? Validation only."""
from collections import Counter, defaultdict
from functools import lru_cache
from math import log, sqrt
import re

import views


# A lightweight role alphabet across unrelated languages. No execution or language service.
ID = re.compile(r'[a-zA-Z_][\w$]{2,79}\b')
DECL = re.compile(r'\b(?:fn|def|func|function|class|type|interface|enum|trait|struct|module|record)\s+$')
SKIP = views._STOP.union('''public private protected static extends implements final string str int bool
    boolean float double long null nil false void char byte value name data name object args kwargs
    test tests assert print printf println result err errormessage message default raise exception throw
    switch case match map set list dict while break continue end for foreach pass try except unless
    var val ref mut namespace package export include typeof async await yields yield super readonly'''.split())


@lru_cache(maxsize=131072)
def pieces(key):
    return frozenset(views._parts(key))


def sites(line):
    if len(line)>512 or line.lstrip().startswith(('//','/*','*','#')):
        return
    for m in ID.finditer(line):
        key=m[0]
        if key.lower() in SKIP or not pieces(key):
            continue
        left=line[:m.start()].rstrip()
        right=line[m.end():].lstrip()
        if DECL.search(line[:m.start()]):
            role='declare'
        elif left.endswith(("'",'"','`')) and right.startswith(("'",'"','`')):
            role='literal'
        elif right.startswith('('):
            role='call'
        elif right.startswith(('=',':')) and not right.startswith(('==','=>','::')):
            role='write'
        elif left.endswith(('.','->','::')):
            role='access'
        else:
            role='read'
        yield key,role


def edited(files,gold):
    result=defaultdict(set)
    for path,ranges in gold.items():
        lines=files[path].decode(errors='replace').split('\n')
        for a,b in ranges:
            if 1<=b-a+1<=5:
                for i in range(a,b+1):
                    for key,role in sites(lines[i-1]):
                        result[key].add((path,role,i-a,b-i))
    return result


def scripts(files,q,gold):
    if not 2<=len(gold)<=10:
        return set()
    terms=views._query(q)[0].keys()
    patterns=set()
    for key,uses in edited(files,gold).items():
        if len(uses)>30:
            continue
        for path,role,_,_ in uses:
            for p,r,left,right in uses:
                if p!=path:
                    patterns.add((role,bool(terms & pieces(key)),r,left,right))
    return patterns


def grammar(stream):
    stats=Counter()
    support=defaultdict(set)
    count=Counter()
    for repo,base,files,cases,*_ in stream:
        for q,gold in cases:
            stats['tasks']+=1
            stats['multi']+=len(gold)>1
            patterns=scripts(files,q,gold)
            stats['linked']+=bool(patterns)
            count.update(patterns)
            for pattern in patterns:
                support[pattern].add(repo)
    stats['distinct']=len(count)
    rules=defaultdict(list)
    for k,n in sorted(count.items()):
        if len(support[k])>=2:
            stats['kept']+=1
            first,spoken,last,a,b=k
            rules[first,spoken,last].append((a,b,n))
    return stats,dict(rules)


@lru_cache(maxsize=8192)
def parse(data):
    lines=data.decode(errors='replace').split('\n')
    return len(lines),[(i,tuple(dict.fromkeys(ss))) for i,line in enumerate(lines,1)
                       if (ss:=list(sites(line)))]


class Join:
    def __init__(self,files,rules):
        self.rules=rules
        self.rows={}
        self.index=defaultdict(list)
        self.length={}
        for p,data in files.items():
            self.length[p],self.rows[p]=parse(data)
            for i,ss in self.rows[p]:
                for key,r in ss:
                    bucket=self.index[key]
                    if len(bucket)<=64:
                        bucket.append((p,i,r))

    def proposals(self,q,paths,exclude):
        terms,groups,_=views._query(q)
        emphasized=groups['title']|groups['marked']|groups['code']
        scores={}
        for rank,path in enumerate(paths[:10],1):
            seeds=[]
            for i,ss in self.rows[path]:
                matched=set().union(*(pieces(k) & terms.keys() for k,_ in ss))
                weight=1+len(matched)+2*len(matched&emphasized)
                for key,role in ss:
                    hits=self.index[key]
                    if 2<=len(hits)<=64 and any(h[0]!=path and h[0] not in exclude for h in hits):
                        named=bool(pieces(key)&terms.keys())
                        seeds.append(((weight+2*named)/sqrt(len(hits)),key,role,named))
            # Keep high query proximity and low ambiguity at source.
            for w,key,role,named in sorted(set(seeds),reverse=True)[:32]:
                for dst,j,r in self.index[key]:
                    if dst==path or dst in exclude:
                        continue
                    for a,b,n in self.rules.get((role,named,r),()):
                        ref=(dst,j-a,j+b)
                        if 1<=ref[1]<=ref[2]<=self.length[dst]:
                            scores[ref]=max(scores.get(ref,0),w*log(1+n)/sqrt(rank))
        return sorted(scores,key=lambda k:(-scores[k],k))
