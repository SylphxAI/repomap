"""Research only. Query ancestors of an exact input base; no revisions from HEAD."""
from collections import Counter, defaultdict
from math import log, sqrt
import re


def records(git, base, paths):
    for subject, changes in changesets(git, base, paths):
        yield subject, set(changes)


def changesets(git, base, paths):
    if not re.fullmatch('[a-f0-9]{40}', base):
        raise ValueError('bad base')
    raw = git('--no-replace-objects', 'log', '--no-merges', '--min-parents=1', '-2000',
              '--no-abbrev', '--no-renames', '--no-relative', '--no-color', '--no-decorate',
              '--no-notes', '--no-show-signature', '--no-ext-diff', '--no-textconv',
              '--raw', '-z', '--format=%x00C%x00%s%x00', base, '--')
    if raw and not raw.endswith(b'\0'):
        raise ValueError('truncated history')
    fields = iter(raw.split(b'\0'))
    current = None
    for field in fields:
        marker = field.lstrip(b'\n')
        if not marker:
            continue
        if marker == b'C':
            if current is not None:
                yield current
            subject = next(fields, None)
            if subject is None:
                raise ValueError('missing subject')
            names = {}
            current = (subject[:1024].decode(errors='replace'), names)
            continue
        path = next(fields, None)
        parts = marker.split()
        if current is None or not marker.startswith(b':') or len(parts) != 5 or not path:
            raise ValueError('unexpected field')
        old, new, before, after, status = parts
        if (new in {b'100644', b'100755'} and status in (b'A', b'M') and
                old in {b':000000',b':100644',b':100755'}):
            name = path.decode(errors='surrogateescape')
            if name in paths:
                if not all(re.fullmatch(rb'[a-f0-9]{40}', oid) for oid in (before,after)):
                    raise ValueError('bad object name')
                names[name] = (before,after) if status == b'M' and before != after else None
    if current is not None:
        yield current


def words(text):
    # Ignore issue numbers, hashes and punctuation. Identifier + camel parts.
    ids = re.findall('[A-Za-z]{3,48}',text)
    parts = re.sub('([a-z])([A-Z])',r'\1 \2',' '.join(ids)).lower().split()
    return {i.lower() for i in ids} | {w for w in parts if len(w)>=3}


def build(records):
    docs = []
    df = Counter()
    touches = Counter()
    for age,(subject,names) in enumerate(records):
        if not 1<=len(names)<=16:
            continue
        terms = words(subject)
        docs.append((terms,sorted(names),age))
        df.update(terms)
        touches.update(names)
    idf = {k: log((len(docs)+1)/(v+.5)) for k,v in df.items()}
    return docs,idf,touches


def predict(history, query):
    docs,idf,touches = history
    heading = words(query.split('\n')[0])
    terms = words(query[:4096])
    # Discount terms frequent in this project's commit vocabulary. Accumulate
    # evidence across separate commits while correcting for popularity.
    scores = defaultdict(float)
    for bag,names,age in docs:
        hits = sorted(bag & terms)
        if not hits:
            continue
        match = sum(idf[k]*(1. if k in heading else .3) for k in hits)
        vote = match**2 / ((len(bag)+4)*sqrt(len(names))*(1+age/1000))
        for path in names:
            scores[path] += vote
    return sorted(scores,key=lambda p:-scores[p]/sqrt(touches[p]+1))


def combine(base, intent):
    # Stable discounted rank fusion: history cannot eject a native top-three
    # path from ten slots on its own. Include source candidates absent in base.
    votes = {p:1/(3+i) for i,p in enumerate(base)}
    for i,p in enumerate(intent[:100]):
        votes[p] = votes.get(p,0.)+.4/(3+i)
    return sorted(votes,key=lambda p:-votes[p])
