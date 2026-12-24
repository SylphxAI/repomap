"""Validation only: conditional ranking of anchored old-side edit intervals."""
from collections import defaultdict

import numpy as np
from scipy.optimize import minimize
from scipy.special import softmax

import budget
import regions


# All placements of a short edit covering an anchor, not just centered windows.
_WIDTH = 8
_LEFT, _RIGHT = np.nonzero(np.add.outer(np.arange(_WIDTH), np.arange(_WIDTH)) < _WIDTH)


def _spans(p, original, pool, limit):
    n = len(p)
    retrieved = set(original)
    for h in pool:
        retrieved.add((h['start'], h['end']))
        if h.get('owner'):
            retrieved.add(tuple(h['owner']))
    valid = sorted((a, b) for a, b in retrieved if 1 <= a <= b <= n)
    mask = np.zeros(n, bool)
    for a, b in valid:
        mask[a-1:b] = True
    order = np.argsort(-p, kind='stable')
    # Also let strong file-wide lexical matches escape a narrow native hit.
    peaks = np.union1d(order[mask[order]][:16], order[:max(4, len(original))])[:, None]
    lo, hi = peaks - _LEFT, peaks + _RIGHT
    ok = (lo >= 0) & (hi < n)
    keys = [n*(a-1) + b-1 for a, b in valid]
    spans = np.union1d(keys, lo[ok]*n + hi[ok])
    i, j = np.divmod(spans, n)
    fits = j-i < limit
    return i[fits], j[fits], np.isin(spans[fits], keys)


def _files(anchor, packed, raw, pool):
    groups, hits = defaultdict(list), defaultdict(list)
    for h in raw:
        groups[h['path']].append((h['start'], h['end']))
    for h in pool:
        hits[h['path']].append(h)
    # Uncaptured files stay intact. Reserve a singleton for each other
    # replaceable slot; every surviving span can then occur in a legal slate.
    data = {f: (b, text) for f, a, b, text in packed if anchor['coef'] and a == 1
            and text and f in groups and len(groups[f]) <= b
            and all(1 <= lo <= hi <= b for lo, hi in groups[f])}
    limit = 1 + sum(budget.length(groups[f])-len(groups[f]) for f in data)
    for f, original in groups.items():
        if f not in data:
            yield f, original, None
            continue
        n, text = data[f]
        x = regions._matrix(1, n, text)
        if x.shape[1] != 41:
            raise ValueError('packed width')
        p = softmax(np.einsum('ij,j->i', x, anchor['coef']))
        yield f, original, (x, p, *_spans(p, original, hits[f], limit))


def _design(x, p, i, j, retrieved):
    w = j-i+1
    # Prior: mean anchor density times an inverse-square length prior.
    # The null alternative (true hunk not proposed) has fixed logit zero.
    mass = np.r_[0., p.cumsum()]
    prior = np.log(np.maximum(mass[j+1]-mass[i], 1e-30)) - 3*np.log(w)
    sums = np.vstack((np.zeros(x.shape[1]), x.cumsum(axis=0)))
    body = (sums[j+1]-sums[i]) / w[:, None]
    before, after = x[np.maximum(i-1, 0)], x[np.minimum(j+1, len(x)-1)]
    first, last = x[i], x[j]
    # lens columns: direct/title/quoted, syntax, log length and indentation.
    edge = [0, 2, 3, 12, 13, 14, 15, 16, 23, 27, 28]
    left = first[:, edge] - before[:, edge]
    right = last[:, edge] - after[:, edge]
    indent = first[:, 28] - last[:, 28]
    features = np.column_stack((np.ones(len(i)), np.log(w), w == 1, w == 2,
                                w > _WIDTH, retrieved, body, left, right,
                                first[:, 24], last[:, 25], first[:, 14], last[:, 23],
                                indent, abs(indent), left[:, -1] > 0, right[:, -1] > 0,
                                np.abs(first[:, 0]-last[:, 0])))
    return features.astype(np.float32), prior


def fit(rows: list[dict]):
    """Return JSON-ready coefficients. Gold never seeds the candidate set."""
    anchor = regions.fit([(r['features'], r['gold']) for r in rows])
    blocks, offsets, targets = [], [], []
    for r in rows:
        for path, _, block in _files(anchor, r['features'], r['raw'], r['pool']):
            gold = r['gold'].get(path)
            if not gold or block is None:
                continue
            x, _, i, j, _ = block
            keys = [len(x)*(a-1)+b-1 for a, b in gold]
            y = np.isin(i*len(x)+j, keys) / len(gold)
            features, prior = _design(*block)
            blocks.append(features)
            offsets.append(prior)
            targets.append(y)
    model = dict(anchor=anchor, coef=[])
    if not blocks:
        return model
    sizes = np.array(list(map(len, blocks)))
    starts = sizes.cumsum()-sizes
    x, prior, y = map(np.concatenate, (blocks, offsets, targets))
    del blocks, offsets, targets

    def objective(coef):
        z = prior + np.einsum('ij,j->i', x, coef)
        peak = np.maximum(0., np.maximum.reduceat(z, starts))
        exp = np.exp(z-peak.repeat(sizes))
        sums = np.exp(-peak) + np.add.reduceat(exp, starts)
        loss = (peak + np.log(sums)).sum() - np.sum(y*z) + 4*(coef @ coef)
        grad = np.einsum('ij,i->j', x, exp/sums.repeat(sizes)-y) + 8*coef
        return loss, grad

    opt = minimize(objective, np.zeros(x.shape[1]), jac=True, method='L-BFGS-B',
                   options={'maxiter': 65})
    if not np.isfinite(opt.fun):
        raise ValueError('invalid interval fit')
    model['coef'] = opt.x.tolist()
    return model


def _offers(original, block, coef):
    if block is None or not coef:
        return [(budget.length(original), 0., original)]
    _, p, i, j, _ = block
    features, prior = _design(*block)
    exact = softmax(np.r_[prior + np.einsum('ij,j->i', features, coef), 0.])[:-1]
    widths = j-i+1
    slots = len(original)
    menus = {}

    def bid(cost, score, plan):
        if cost not in menus or score > menus[cost][1]:
            menus[cost] = cost, score, plan

    def value(coverage, prob, cost):
        return coverage / (1 + cost/480) + 2.5*prob

    # Always offer native coverage. Fill all but one slot with high-probability
    # exact attempts, then price every completion against *uncovered* mass.
    if len(set(original)) == slots:
        covered = np.zeros(len(p), bool)
        for a, b in original:
            covered[a-1:b] = True
        is_raw = np.isin(i*len(p)+j, [len(p)*(a-1)+b-1 for a, b in original])
        cost = budget.length(original)
        bid(cost, value(p[covered].sum(), exact[is_raw].sum(), cost), original)
    order = np.argsort(-exact, kind='stable')
    for width in ((1, _WIDTH) if slots > 1 else (1,)):
        chosen = order[widths[order] <= width][:slots-1]
        prefix = [(int(i[k])+1, int(j[k])+1) for k in chosen]
        remaining = p.copy()
        for a, b in prefix:
            remaining[a-1:b] = 0
        mass = np.r_[0., remaining.cumsum()]
        coverage = 1-mass[-1] + mass[j+1]-mass[i]
        costs = widths + budget.length(prefix)
        scores = value(coverage, exact[chosen].sum()+exact, costs)
        scores[chosen] = -np.inf
        ranked = np.argsort(-scores, kind='stable')
        _, first = np.unique(costs[ranked], return_index=True)
        for k in ranked[first]:
            if np.isfinite(scores[k]):
                bid(int(costs[k]), scores[k], prefix + [(int(i[k])+1, int(j[k])+1)])
    return list(menus.values())


def predict(model, packed, raw, pool):
    """Spend the native query budget without moving or dropping path slots."""
    menus = {f: _offers(original, block, model['coef']) for f, original, block
             in _files(model['anchor'], packed, raw, pool)}
    cap = sum(h['end']-h['start']+1 for h in raw)
    plan = budget.frontier(menus.values(), cap)
    choices = dict(zip(menus, map(iter, plan), strict=True))
    out = []
    for h in raw:
        a, b = next(choices[h['path']])
        out.append(dict(path=h['path'], start=a, end=b))
    return out


def candidates(model, packed, raw, pool):
    """Individual affordable spans before ranking, not jointly feasible sets."""
    out = {(h['path'], h['start'], h['end']) for h in raw}
    for path, _, block in _files(model['anchor'], packed, raw, pool):
        if block is not None and model['coef']:
            _, _, i, j, _ = block
            out.update((path, int(a)+1, int(b)+1) for a, b in zip(i, j))
    return out
