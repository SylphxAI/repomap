"""Old-side read locations from first-parent origin groups on an exact base."""
from collections import Counter
from math import log, sqrt
import re

from intent import words
import training


def history(work, base):
    if not re.fullmatch('[a-f0-9]{40}',base):
        raise ValueError('bad base')
    entries = training.git(work, 'log', '--first-parent', '-1001', '-z', '--format=%H %s', base, '--')
    records = [line.partition(b' ') for line in entries.split(b'\0') if line]
    if not records or records[0][0]!=base.encode():
        raise ValueError('history drift')
    origin = records[-1][0].decode()
    terms = {key:(rank, words(title[:1024].decode(errors='replace')))
             for rank,(key,_,title) in enumerate(records[:-1])}
    counts = Counter(w for _,items in terms.values() for w in items)
    idf = {k:log((len(terms)+1)/(v+.5)) for k,v in counts.items()}
    return origin+'..'+base,terms,idf


def groups(work, revs, terms, path, data):
    if not terms:
        return []
    result=training.git(work,'blame','--no-follow','--first-parent','--incremental',
                        '--no-textconv',revs,'--',path)
    spans=[]
    for key,line,size in re.findall(rb'^([a-f0-9]{40}) \d+ (\d+) (\d+)$',result,re.M):
        spans.append((int(line),int(size),key))
    total=data.count(b'\n')+int(bool(data) and not data.endswith(b'\n'))
    cursor=1
    blocks=[]
    for start,size,key in sorted(spans):
        if cursor!=start or not size:
            raise ValueError('bad attribution')
        cursor+=size
        if key in terms:
            if blocks and blocks[-1][2]==key and blocks[-1][1]==start-1:
                start=blocks.pop()[0]
            blocks.append((start,cursor-1,key))
    if cursor!=total+1:
        raise ValueError('incomplete attribution')
    return blocks


def predict(query, raw, terms, idf, blocks):
    """One guess per original read, never longer. Preserve singleton reads."""
    q=words(query)
    proposed=[]
    pools=[]
    for h in raw:
        p,a,b=h['path'],h['start'],h['end']
        options=[]
        for start,end,key in blocks[p]:
            if start>b or end<a:
                continue
            age,title=terms[key]
            match=sum(idf[w] for w in sorted(q & title))/sqrt(3+len(title))
            score=(1+match)/(1+age/100)**.5
            if end-start<=b-a:
                options.append((score/(end-start+1)**.25,start,end))
        options.sort(key=lambda t:(-t[0],t[1],t[2]))
        pools.append([(p,i,j) for _,i,j in options])
        if options and a!=b:
            _,a,b=options[0]
        proposed.append(dict(path=p,start=a,end=b))
    return proposed,pools
