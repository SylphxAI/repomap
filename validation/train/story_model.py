"""Project-held-out anchor probabilities. Only numeric features leave the featurizer."""

import lightgbm as lgb
import numpy as np


def fit(x,y):
    return lgb.train(dict(objective='binary',verbosity=-1,num_leaves=23,
                          learning_rate=.055, min_data_in_leaf=90, lambda_l2=2.,
                          feature_fraction=.75, seed=3840, deterministic=True,
                          force_col_wise=True, num_threads=4),
                     lgb.Dataset(x,label=y),num_boost_round=180)


def stack(x, matrix, logits):
    n,k,_ = matrix.shape
    if n==1:
        return np.concatenate([x,[[logits[0],0.,0.]],matrix[:,0]*0,matrix[:,0]*0],axis=1)
    belief = np.tile(logits[:k],(n,1))
    # Never include self, even when it would be the most likely anchor.
    np.fill_diagonal(belief,-np.inf)
    rank = np.argsort(-belief,axis=1,kind='stable')[:,:min(3,k-1)]
    picks = np.arange(n)[:,None],rank
    closest = belief[picks]
    selected = matrix[picks]
    return np.column_stack([x,logits,closest[:,0],logits-closest[:,0],
                            selected[:,0],selected.max(axis=1)]).astype(np.float32)


def fit_all(blocks):
    # Each block is a training repo, with ragged slates on disk for stage two.
    x = np.concatenate([b[0] for b in blocks])
    y = np.concatenate([b[1] for b in blocks])
    groups = np.repeat(np.arange(len(blocks))%5,[len(b[0]) for b in blocks])
    logits = np.full(len(x),np.nan)
    for i in range(5):
        test = groups==i
        model = fit(x[~test],y[~test])
        logits[test] = model.predict(x[test],raw_score=True,num_threads=4)
    if not np.isfinite(logits).all():
        raise ValueError('missing out-of-fold predictions')
    base = fit(x,y)
    result = []
    start = 0
    for rows,_,path in blocks:
        with path.open('rb') as f:
            used = 0
            while used<len(rows):
                pairs = np.load(f,allow_pickle=False)
                end = start+len(pairs)
                result.append(stack(x[start:end],pairs,logits[start:end]))
                used += len(pairs)
                start = end
            if used!=len(rows) or f.read(1):
                raise ValueError('pair count drift')
    return base,fit(np.concatenate(result),y)


def infer(models,x,matrix):
    base,more = models
    first = base.predict(x,raw_score=True,num_threads=1)
    return more.predict(stack(x,matrix,first),raw_score=True,num_threads=1)


def blend(raw,paths,logits):
    # Preserve the three highest native results. Trade log-odds and log native depth.
    control = raw[:10]
    score = dict(zip(paths,logits,strict=True))
    if len(score)!=len(paths) or len(raw)!=len(set(raw)):
        raise ValueError('duplicate file')
    depths = {p:i for i,p in enumerate(raw)}
    def key(p):
        return score.get(p,-7.) - .85*np.log(3+depths.get(p,100))
    order = sorted(dict.fromkeys(raw[:10]+paths),key=key,reverse=True)
    kept = set(control[:3])
    for p in order:
        if len(kept)==len(control):
            break
        if p in control or len(kept.difference(control))<5:
            kept.add(p)
    # Do not gratuitously reorder survivors.
    return [p for p in control if p in kept]+[p for p in order if p in kept and p not in control]
