"""Validation only: conditional edit location within retrieved regions."""

from base64 import b64decode, b64encode
from collections import Counter
from math import log, log1p
import re

import numpy as np
from scipy.optimize import minimize


# Only inspect raw hits. Cap pathological generated blocks, not individual
# candidate lists: an oversized hit is retained intact, never subsampled.
_LIMIT = 1024
_OVERLAP = .15
_WORD = re.compile(r'\w+')
_PART = re.compile(r'_+|(?<=[a-z0-9])(?=[A-Z])|(?<=[A-Z])(?=[A-Z][a-z])')
_STOP = set('the and that but for are not has have this with when from then was '
            'you its can will how what there which into should does would'.split())
_COMMENT = ('//', '/*', '* ', '///', '-- ', '# ')
_DECL = re.compile(r'^(?:(?:pub|public|private|static|async|internal|protected)\s+)*'
                   r'(?:fn|func|def|class|type|struct|interface|enum|impl|trait)\b')
_BRANCH = re.compile(r'^(?:}\s*)?(?:if|else|case|match|switch|for|while|catch|except)\b')


def _terms(text):
    for word in _WORD.findall(text):
        low = word.lower()
        if len(low) >= 2 and low not in _STOP:
            yield low
        if '_' in word or not word.islower():
            for part in _PART.split(word):
                if 2 <= len(part) < len(word) and part.lower() not in _STOP:
                    yield part.lower()


def _rows(src, query, title, tf, quoted):
    words = [set(_terms(s)) & tf.keys() for s in src]
    freq = Counter(w for terms in words for w in terms)
    n = len(src)
    weight = {w: (1 + log((n + 1)/(count + 1))) * (1 + .25 * log(tf[w]))
              for w, count in freq.items()}
    # Saturation avoids giving very long lines or repetitive reports undue mass.
    def score(terms):
        return log1p(sum(weight[t] for t in sorted(terms)))

    direct = [score(w) for w in words]
    peak = max(direct) or 1
    rows = []
    for i, line in enumerate(src):
        s = line.strip()
        w = words[i]
        left = set().union(*words[max(0, i-3):i])
        right = set().union(*words[i+1:i+4])
        comment = s.startswith(_COMMENT)
        code = not comment and bool(_WORD.search(s))
        expr = any(c in s for c in '=!<>+-*/&|%?')
        literal = any(c in s for c in "'\"`") or any(c.isdigit() for c in s)
        before = src[i-1].strip() if i else ''
        after = src[i+1].strip() if i+1 < n else ''
        rows.append((
            direct[i], direct[i]/peak, score(w & title), score(w & quoted),
            score(left - w), score(right - w), score(w - left - right),
            direct[i] if code and (expr or literal or '(' in s) else 0,
            len(s) >= 9 and s in query, i == 0, i == n-1, i / n,
            not code, comment, bool(_DECL.match(s)), bool(_BRANCH.match(s)),
            s.startswith(('return ', 'throw ', 'raise ')), expr, literal,
            '=' in s, '(' in s, '.' in s, '[' in s, s.endswith(('{', ':')),
            not before, not after, before.startswith(_COMMENT),
            log1p(len(s)), log1p(len(line) - len(line.lstrip())),
        ))
    return np.clip(np.rint(np.asarray(rows)*32), 0, 255).astype('u1')


def capture(query: str, files: dict[str, bytes], row: dict):
    """Return JSON-ready per-hit matrices. No history, labels or side effects."""
    query = query[:16384]
    title = set(_terms(query.partition('\n')[0]))
    tf = Counter(_terms(query))
    quoted = set(_terms(' '.join(query.split('`')[1::2])))
    result = []
    sources = {}
    for hit in row['raw'][:10]:
        path, a, b = hit['path'], hit['start'], hit['end']
        if path not in sources:
            raw = files.get(path, b'')
            sources[path] = raw.split(b'\n') if raw else []
            if raw.endswith(b'\n'):
                sources[path].pop()
        lines = sources[path]
        if not 1 <= a <= b <= len(lines):
            continue
        encoded = ''
        if 1 < b-a+1 <= _LIMIT:
            src = [s[:192].decode('utf-8', 'replace') for s in lines[a-1:b]]
            x = _rows(src, query, title, tf, quoted)
            encoded = b64encode(x.tobytes()).decode('ascii')
        result.append([path, a, b, encoded])
    return result


def _matrix(a, b, encoded):
    return np.frombuffer(b64decode(encoded), dtype='u1').reshape(b-a+1, -1) / 32.


def fit(samples):
    """Learn conditional line mass and the prior chance of a singleton edit."""
    blocks, targets, weights = [], [], []
    single, total = 2., 4.
    for features, gold in samples:
        groups = []
        for path, a, b, encoded in features:
            if not encoded:
                continue
            y = np.zeros(b-a+1)
            count = singles = 0
            for start, end in gold.get(path, ()):
                lo, hi = max(start, a), min(end, b)
                if lo <= hi:
                    count += 1
                    singles += start == end
                    # Give single-line changes twice the influence: unlike
                    # arbitrary interior lines they can earn exact credit.
                    y[lo-a:hi-a+1] += (1 + (start == end))/(hi-lo+1)
            if count:
                groups.append((_matrix(a, b, encoded), y/y.sum(), singles/count))
        for x, y, frac in groups:
            weight = 1 / len(groups)
            single += weight * frac
            total += weight
            blocks.append(x)
            targets.append(y)
            weights.append(weight)
    if not blocks:
        return {'coef': [], 'singleton': .5}
    x = np.concatenate(blocks)
    y = np.concatenate(targets)
    sizes = np.array(list(map(len, blocks)))
    starts = np.cumsum(sizes) - sizes
    weights = np.array(weights)
    per_line = weights.repeat(sizes)
    scale = np.maximum(.35, x.std(axis=0))
    x /= scale

    def objective(w):
        z = np.einsum('ij,j->i', x, w)
        z -= np.maximum.reduceat(z, starts).repeat(sizes)
        p = np.exp(z)
        sums = np.add.reduceat(p, starts)
        p /= sums.repeat(sizes)
        loss = weights @ np.log(sums) - np.sum(per_line*y*z) + 6*(w @ w)
        grad = np.einsum('ij,i->j', x, per_line*(p-y)) + 12*w
        return loss, grad

    opt = minimize(objective, np.zeros(len(scale)), jac=True, method='L-BFGS-B',
                   options={'maxiter': 70})
    if not np.isfinite(opt.fun):
        raise ValueError('invalid region fit')
    return {'coef': (opt.x/scale).tolist(), 'singleton': single/total}


def predict(model, features):
    """Budgeted raw-or-point decision with coverage credit for nested hits."""
    candidates = []
    for path, a, b, encoded in features[:10]:
        if not encoded or not model['coef']:
            candidates.append((path, a, b, None))
            continue
        x = _matrix(a, b, encoded)
        z = np.einsum('ij,j->i', x, model['coef'])
        p = np.exp(z-z.max())
        p /= p.sum()
        candidates.append((path, a, b, p))

    # Spend one slot per raw hit in raw order. Protect broad uncertain
    # coverage; allow extra points when a second hit covers the same lines.
    chosen = [(path, a, b) for path, a, b, _ in candidates]
    for i, (path, a, b, p) in enumerate(candidates):
        if p is None:
            continue
        covered = np.zeros(len(p), dtype=bool)
        used = set()
        for j, (q, lo, hi) in enumerate(chosen):
            if i != j and path == q and a <= hi and b >= lo:
                covered[max(0, lo-a):hi-a+1] = True
                if lo == hi:
                    used.add(lo)
        gain = p * (model['singleton'] + _OVERLAP * ~covered)
        for n in used:
            gain[n-a] = -1
        k = int(gain.argmax())
        if gain[k] >= _OVERLAP * p[~covered].sum():
            chosen[i] = path, a+k, a+k

    # Rank spare coverage and exact attempts together. A point selected
    # above may be paired with the original region to recover its coverage.
    chosen = list(dict.fromkeys(chosen))
    if len(chosen) < 10:
        extra = {}
        for rank, (path, a, b, p) in enumerate(candidates, 1):
            if p is None:
                continue
            remaining = p.copy()
            for q, lo, hi in chosen:
                if path == q and a <= hi and b >= lo:
                    remaining[max(0, lo-a):hi-a+1] = 0
            if remaining.sum():
                extra[path, a, b] = max(extra.get((path, a, b), 0),
                                        _OVERLAP * remaining.sum()/rank**.5)
            utility = model['singleton']*p + _OVERLAP * remaining
            for k in np.argsort(-utility, kind='stable')[:10]:
                n = a + int(k)
                point = path, n, n
                if point not in chosen:
                    extra[point] = max(extra.get(point, 0), utility[k]/rank**.5)
        chosen.extend(sorted(extra, key=extra.get, reverse=True)[:10-len(chosen)])
    return [dict(path=q, start=lo, end=hi) for q, lo, hi in chosen]
