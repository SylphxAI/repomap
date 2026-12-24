"""Complete-edit-set selection and its marginal ranking control (SETS.md)."""

import numpy as np


_K = 8
_LIMIT = 10
_LOCKED = 2
_STEPS = 8
# Row r lists the nine positions retained when replacing position r + 2.
_KEEP = np.array([[j for j in range(_LIMIT) if j != i]
                  for i in range(_LOCKED, _LIMIT)])


def _prefix(w):
    """Result[d, ..., i] = elementary symmetric sum of degree d on w[..., :i]."""
    p = np.empty((_K + 1, *w.shape[:-1], w.shape[-1] + 1))
    p[0] = 1.0
    p[1:, ..., 0] = 0.0
    for d in range(1, _K + 1):
        # Partition products by the position of their last factor.
        np.cumsum(p[d - 1, ..., :-1] * w, axis=-1, out=p[d, ..., 1:])
    return p


def _slate(weights, masses):
    """Return mass / normalizer (degree first) and per-file inclusion probability."""
    order = np.argsort(weights, axis=1, kind="stable")
    w = np.take_along_axis(weights, order, axis=1)
    prefix = _prefix(w)
    z = prefix[1:, :, -1]
    coeff = np.divide(masses.T, z, out=np.zeros_like(z), where=z > 0)

    # In each mode the inclusion gap between adjacent files i-1 and i is
    # (w_i - w_{i-1}) * sum_k coeff_k * e_{k-1}(all except that pair).
    # Products containing both cancel analytically. Start with a zero-weight
    # sentinel, so every increment is nonnegative and equal weights tie exactly.
    left = prefix[:_K, :, np.maximum(0, np.arange(w.shape[1]) - 1)]
    right = _prefix(w[:, ::-1])[:_K, :, -2::-1]
    slope = np.zeros_like(w)
    for d in range(_K):
        # Convolve prefix degree d with suffix degree k-1-d.
        slope += left[d] * np.einsum("km,kmf->mf", coeff[d:], right[:_K - d])
    inclusion = np.cumsum(np.diff(w, axis=1, prepend=0.0) * slope, axis=1)
    np.put_along_axis(slope, order, inclusion, axis=1)
    return coeff, slope.sum(axis=0)


def _success(weights, coeff, selected):
    e = _prefix(np.sort(weights[:, selected], axis=-1))[1:, :, -1]
    return (coeff * e).sum()


def _climb(weights, coeff, start):
    selected = start.copy()
    outside = np.ones(weights.shape[1], dtype=bool)
    outside[selected] = False
    for _ in range(_STEPS):
        # Row-major argmax ties go to the lowest outgoing, then incoming index.
        slots = np.argsort(selected[_LOCKED:]) + _LOCKED
        old = selected[slots]
        new = np.flatnonzero(outside)
        kept = selected[_KEEP[slots - _LOCKED]]
        # Recompute on the retained nine; never subtract a dominant term from
        # a symmetric sum. The exact gain only needs the changed weight factor.
        e = _prefix(np.sort(weights[:, kept], axis=-1))[:_K, ..., -1]
        slope = np.einsum("km,kmo->mo", coeff, e)
        change = weights[:, None, new] - weights[:, old, None]
        gains = np.einsum("mo,moi->oi", slope, change)
        i, j = divmod(int(gains.argmax()), len(new))
        if gains[i, j] <= 0.0:
            break
        outside[old[i]] = True
        outside[new[j]] = False
        selected[slots[i]] = new[j]
    return selected


def choose(weights: np.ndarray, masses: np.ndarray) -> tuple[list[int], list[int]]:
    """Select from real files in native order, preserving the first two.

    weights: positive, max-centered exponentiated logits (4, n).
    masses: joint mode/size masses (4, 8), zero for k > n. Outside mass
    contributes neither success nor inclusion; do not renormalize it away.
    """
    n = weights.shape[1]
    native = np.arange(min(n, _LIMIT))
    if n <= _LOCKED:
        return native.tolist(), native.tolist()
    coeff, inclusion = _slate(weights, masses)
    # Stable descending sort keeps lower file indices first on equal marginals.
    ranking = _LOCKED + np.argsort(-inclusion[_LOCKED:], kind="stable")
    marginal = np.concatenate((native[:_LOCKED], ranking[:_LIMIT - _LOCKED]))
    if n <= _LIMIT:
        return native.tolist(), marginal.tolist()

    best = _climb(weights, coeff, native)
    other = _climb(weights, coeff, marginal)
    if _success(weights, coeff, other) > _success(weights, coeff, best):
        best = other
    return best.tolist(), marginal.tolist()
