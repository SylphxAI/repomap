"""Repository-independent file choices from repomap-features captures.

Only training uses gold and repository grouping. No vocabulary is learned:
path components are used solely for equality tests within the current list.
"""
from collections import Counter

import views
import numpy as np
from scipy.optimize import minimize
from scipy.special import softmax


def _design(files, graph=False):
    n = len(files)
    rank = np.arange(1., n + 1.)
    prior = -np.log(rank)
    x = [f['x'] for f in files]

    def col(k):
        return np.array([v.get(k, 0.) for v in x], dtype=float)

    def log(k):
        return np.log1p(np.maximum(0., col(k)))

    def relative(v):
        return v / max(.025, v.max())

    score = col('score_ratio').clip(0, 1)
    mass = log('mass_ratio')
    size = log('lines')
    hits = log('hits')
    authority = log('pagerank')
    incoming, outgoing = log('in_degree'), log('out_degree')
    links_in, links_out = log('from_leaders'), log('to_leaders')
    link = links_in + links_out
    # Leaders cannot vote for themselves. Discount the missing vote rather
    # than mechanically penalizing files at the very top of the list.
    available = sum(1 / rank[:5]) - np.where(rank <= 5, 1 / rank, 0.)
    directory = col('same_dir') / np.maximum(.5, available)
    community = col('community') / np.maximum(.5, available)
    core = col('core')
    test = col('test')
    out = [prior, 1 / rank, -log('hit_rank'), score, np.log(.04 + score),
           (1 - col('prev_ratio')).clip(0, 1), (1 - col('next_ratio')).clip(0, 1),
           mass, hits, hits / (1 + size), log('first_span'), size,
           log('bytes') - size, log('symbols'), log('depth'), authority,
           incoming, outgoing, links_in, links_out, log('first_link'),
           directory, community, col('code'), core, test, col('doc'), col('symbol_exact')]
    # Fractions shrink on long, noisy reports. Preserve competitive strength
    # across query lengths, while keeping a saturated absolute signal too.
    for key in ('stem', 'path', 'symbol', 'symbol_best', 'hit_symbol', 'matched',
                'content', 'best_line', 'body_only', 'coverage'):
        v = col(key)
        out.extend((np.sqrt(v), relative(v)))
    keys = list(views.KEYS)
    if graph:
        keys.extend(f'graph_{j}' for j in range(8))
    for key in keys:
        v = col(key)
        out.extend((np.sqrt(v), relative(v)))
    name = relative(np.maximum(col('symbol_best'), col('stem')))
    evidence = relative(col('coverage'))
    # Small, more heavily regularized interaction block. In particular a
    # connection to leaders is less distinctive for a high-degree hub.
    interactions = [link / (1 + incoming + outgoing), (link > 0) * 1.,
                    link * evidence, directory * evidence, community * name,
                    core * score, core * name, test * score, test * evidence,
                    name * score, name * hits, mass * score, authority * score,
                    evidence / (1 + size), np.maximum(0, size - 6.)]
    features = np.column_stack(out + interactions)
    if not np.isfinite(features).all():
        raise ValueError('invalid capture features')
    features -= features.mean(axis=0)
    features[:, len(out):] *= .45
    return prior, features


def _relations(files, anchor):
    """One directed choice context; no cross-query path identities."""
    def parts(f):
        directory, _, leaf = f['path'].rpartition('/')
        stem, dot, ext = leaf.rpartition('.')
        return directory, directory.rpartition('/')[0], stem if dot else leaf, ext if dot else ''

    d, p, stem, ext = parts(files[anchor])
    a = files[anchor]['x']
    rows = []
    for f in files:
        directory, parent, s, e = parts(f)
        x = f['x']
        same = d == directory
        sibling = not same and (d == parent or directory == p or (p and p == parent))
        opposite = a.get('test', 0) != x.get('test', 0)
        rows.append((same, bool(sibling), bool(ext and ext == e), bool(stem and stem == s),
                     opposite, same and opposite, same * x.get('core', 0),
                     same * x.get('score_ratio', 0),
                     np.log1p(x.get('first_link', 0)) if anchor == 0 else 0.))
    return np.asarray(rows, dtype=float)


def fit(rows, graph=False):
    """Jointly fit unconditional and companion choices with a rank offset.

    Each true file competes against negatives, never against its partners.
    A smooth maximum over these losses emphasizes the last missing file.
    Conditional copies see one true partner as context, never the target.
    """
    useful = []
    for row in rows:
        files = row['files']
        pos = [i for i, f in enumerate(files) if f['path'] in row['gold']]
        if 0 < len(pos) < len(files):
            useful.append((files, pos, len(row['gold']), row.get('repo')))
    if not useful:
        return {'weights': [], 'pair': [], 'mix': 0.}
    counts = Counter(repo for _, _, _, repo in useful)
    typical = len(useful) / len(counts)
    weights, blocks, offsets, contexts, lengths, group_sizes = [], [], [], [], [], []
    multi = total = 0.
    for files, pos, gold_count, repo in useful:
        w = np.clip(np.sqrt(typical / counts[repo]), .4, 2.)
        complete = len(pos) == gold_count <= 10
        w *= 1. if complete else .45
        if complete:
            total += w
            multi += w * (len(pos) > 1)
        prior, x = _design(files, graph)
        neg = [i for i in range(len(files)) if i not in pos]
        paired = 1 < len(pos) <= 10
        # One anchor per positive, cycling in retrieval order, bounds cost.
        for conditional in range(1 + paired):
            weights.append(w * ((.4 if conditional else .6) if paired else 1.))
            group_sizes.append(len(pos))
            for k, i in enumerate(pos):
                ids = [i, *neg]
                lengths.append(len(ids))
                offsets.append(prior[ids])
                blocks.append(x[ids])
                if conditional:
                    contexts.append(_relations(files, pos[k - 1])[ids])
                else:
                    contexts.append(np.zeros((len(ids), 9)))

    features = np.vstack(blocks)
    scale = np.maximum(.35, features.std(axis=0))
    # Keep interactions under stronger shrinkage even on large scales.
    scale[-15:] = np.maximum(scale[-15:], .7)
    matrix = np.column_stack((features / scale, np.vstack(contexts) * 1.5))
    del blocks, contexts, features
    offset = np.concatenate(offsets)
    starts = np.cumsum(lengths) - lengths
    groups = np.cumsum(group_sizes) - group_sizes
    w = np.asarray(weights)
    ridge = max(8., .012 * w.sum())

    def objective(beta):
        logits = offset + np.einsum('ij,j->i', matrix, beta)
        logits -= np.maximum.reduceat(logits, starts).repeat(lengths)
        exp = np.exp(logits)
        sums = np.add.reduceat(exp, starts)
        loss = np.log(sums) - logits[starts]
        # Equal positive weights plus a soft worst-case term for ALL@10.
        peak = np.maximum.reduceat(loss, groups)
        tail = np.exp(loss - peak.repeat(group_sizes))
        z = np.add.reduceat(tail, groups)
        avg = np.add.reduceat(loss, groups) / group_sizes
        value = w @ (.55 * avg + .45 * (peak + np.log(z / group_sizes)))
        alpha = (.55 * w / group_sizes).repeat(group_sizes) + (.45 * w / z).repeat(group_sizes) * tail
        residual = exp / sums.repeat(lengths)
        residual[starts] -= 1.
        grad = np.einsum('ij,i->j', matrix, residual * alpha.repeat(lengths))
        return value + .5 * ridge * (beta @ beta), grad + ridge * beta

    result = minimize(objective, np.zeros(matrix.shape[1]), jac=True, method='L-BFGS-B')
    if not result.success:
        raise RuntimeError('file choice optimizer failed')
    return {'graph': graph, 'weights': (result.x[:len(scale)] / scale).tolist(),
            'pair': (result.x[len(scale):] * 1.5).tolist(),
            'mix': float(min(.6, (multi + 1.) / (total + 5.)))}


def rank(model, row):
    """Choose a lead independently, then mix companions of selected anchors."""
    files = row['files']
    if len(files) < 2 or not model['weights']:
        return [f['path'] for f in files]
    prior, x = _design(files, model.get('graph', False))
    # Retain part of the unmodified retrieval prior under query shift.
    scores = prior + .85 * (x @ model['weights'])
    order, contexts = [], []
    remaining = list(range(len(files)))
    mix = model['mix']
    while remaining and len(order) < 10:
        base = scores[remaining]
        utility = softmax(base)
        if contexts:
            # Temper anchor confidence; normalize conditional probabilities
            # only over slots still available, not already selected files.
            anchors = softmax(scores[order] / 1.25)
            alternatives = np.asarray(contexts)[:, remaining] + base
            utility = (1 - mix) * utility + mix * (anchors @ softmax(alternatives, axis=1))
            # Require a modest improvement to displace an original top-ten.
            utility *= np.where(np.asarray(remaining) < 10, 1.12, 1.)
        winner = remaining.pop(int(np.argmax(utility)))
        order.append(winner)
        contexts.append((_relations(files, winner) @ model['pair']).clip(-2., 2.))
    order.extend(sorted(remaining, key=lambda i: -scores[i]))
    return [files[i]['path'] for i in order]


def evaluate(model, rows, counts):
    for row in rows:
        gold = set(row['gold'])
        base = [f['path'] for f in row['files']]
        order = rank(model, {'files': row['files']})
        if len(set(base)) != len(base) or sorted(base) != sorted(order) or not gold:
            raise ValueError('invalid comparison')
        multi = len(gold) > 1
        counts['queries'] += 1
        counts['multi'] += multi
        counts['ceiling'] += gold.issubset(base)
        counts['ceiling_multi'] += multi and gold.issubset(base)
        success = []
        for prefix, paths in [('base', base), ('model', order)]:
            hit = gold.issubset(paths[:10])
            success.append(hit)
            counts[prefix+'_top1'] += bool(paths) and paths[0] in gold
            counts[prefix+'_all10'] += hit
            counts[prefix+'_multi10'] += hit and multi
            counts[prefix+'_rr_sum'] += next((1/i for i,p in enumerate(paths,1) if p in gold),0.)
        counts['wins'] += success == [False, True]
        counts['losses'] += success == [True, False]


def summarize(counts):
    for key in ('base', 'model'):
        counts[key + '_mrr'] = counts.pop(key + '_rr_sum') / counts['queries']
    return dict(counts)
