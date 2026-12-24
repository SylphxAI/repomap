"""CPU pair affinity from sampled companion slates, not calibrated probabilities.

Training consumes a nonempty stream of (x, y). Each slate has 2..64 rows
of finite float32 pair features, a common positive feature width, and a bool
mask marking all true coedit companions (at least one). Other rows are sampled
hard negatives. Neither position nor other candidates are scorer inputs.

Standardize each feature over all training rows (population SD floored at
1e-6), then clip to [-8, 8]. The shared float32 MLP has ReLU hidden layers
of widths 64 and 32, each with 10% dropout during training, then one linear
logit without bias. For each slate with positive set P, minimize
    -sum(log softmax(scores)[i] for i in P) / len(P)
where the denominator of the softmax includes every real row in that slate.
Average equally over slates. No sampling correction or auxiliary loss.

Fixed recipe: seed 3840, ten shuffled passes, batches of up to 256 slates,
AdamW (lr 0.002, weight decay 0.01, default betas and epsilon), four CPU
threads. Reproducibility assumes the same input stream, libraries and CPU.
"""

import hashlib
from collections.abc import Iterable

import numpy as np
import torch
from torch import nn

_SEED, _BATCH, _EPOCHS = 3840, 256, 10
_MAX_ROWS, _BLOCK = 64, 32768


def _check_features(x, width):
    if (x.ndim != 2 or not x.shape[1] or x.dtype != np.float32
            or (width is not None and x.shape[1] != width) or not np.isfinite(x).all()):
        raise ValueError("expected a finite float32 matrix with consistent feature width")


def _collect(examples):
    # Copy each slate immediately: the producer can reuse buffers. Keep only
    # real feature rows, in one growable buffer shared with NumPy (no stack).
    data = bytearray()
    positives, lengths = [], []
    width = None
    for x, y in examples:
        _check_features(x, width)
        n, width = x.shape
        if not 2 <= n <= _MAX_ROWS:
            raise ValueError("expected 2..64 training rows per slate")
        if y.shape != (n,) or y.dtype != np.bool_ or not y.any():
            raise ValueError("expected one bool per row and at least one positive")
        data.extend(x.tobytes())
        mask = np.zeros(_MAX_ROWS, dtype=bool)
        mask[:n] = y
        positives.append(mask)
        lengths.append(n)
    if not lengths:
        raise ValueError("fit requires at least one slate")
    x = np.frombuffer(data, dtype=np.float32).reshape(-1, width)
    return x, np.stack(positives), np.array(lengths)


def _normalize(x, mean, scale):
    # Float64 arithmetic until after clipping, even for extreme float32 inputs.
    z = x - mean
    z /= scale
    return np.ascontiguousarray(np.clip(z, -8, 8, out=z), dtype=np.float32)


def _standardize(x):
    # Never materialize a full float64 copy of the training matrix.
    mean = x.mean(axis=0, dtype=np.float64)
    ss = np.zeros_like(mean)
    for i in range(0, len(x), _BLOCK):
        centered = x[i:i + _BLOCK] - mean
        ss += np.einsum("ij,ij->j", centered, centered)
    scale = np.maximum(np.sqrt(ss / len(x)), 1e-6)
    for i in range(0, len(x), _BLOCK):
        block = x[i:i + _BLOCK]
        block[:] = _normalize(block, mean, scale)
    return mean, scale


def _listwise_loss(scores, positives, valid):
    """Restore packed scores to slate order; padding gets no softmax mass."""
    logits = scores.new_full(valid.shape, -torch.inf)
    logits.masked_scatter_(valid, scores)
    logp = logits.log_softmax(dim=1)
    # Mask rather than multiply: padding has log probability -inf.
    return -(logp.masked_fill(~positives, 0).sum(1) / positives.sum(1)).mean()


class ConstellationModel:
    def __init__(self, mean, scale, net):
        self._mean, self._scale = mean, scale
        self._weights = tuple(p.detach().numpy() for p in net.parameters())

    def logits(self, x: np.ndarray) -> np.ndarray:
        """Return a raw float32 score per row, including singleton requests."""
        _check_features(x, len(self._mean))
        z = _normalize(x, self._mean, self._scale)
        w1, b1, w2, b2, out = self._weights
        # Fixed row-wise reductions avoid GEMV vs GEMM rounding differences
        # between a singleton and that same pair in a larger request.
        z = np.maximum(np.einsum("ij,kj->ik", z, w1) + b1, 0)
        z = np.maximum(np.einsum("ij,kj->ik", z, w2) + b2, 0)
        return np.einsum("ij,j->i", z, out[0])

    def digest(self) -> str:
        """SHA-256 of the scoring recipe version, normalization and weights."""
        h = hashlib.sha256(b"constellation-v1\0")
        for a in (self._mean, self._scale, *self._weights):
            h.update(f"{a.dtype.str}:{a.shape}:".encode("ascii"))
            h.update(a.tobytes())
        return h.hexdigest()


def _train(x, positives, lengths):
    torch.default_generator.manual_seed(_SEED)
    rng = np.random.default_rng(_SEED)
    options = dict(device="cpu", dtype=torch.float32)
    net = nn.Sequential(
        nn.Linear(x.shape[1], 64, **options), nn.ReLU(), nn.Dropout(0.1),
        nn.Linear(64, 32, **options), nn.ReLU(), nn.Dropout(0.1),
        nn.Linear(32, 1, bias=False, **options),
    )
    optimizer = torch.optim.AdamW(net.parameters(), lr=0.002, weight_decay=0.01)
    starts = lengths.cumsum() - lengths
    columns = np.arange(_MAX_ROWS)
    for _ in range(_EPOCHS):
        order = rng.permutation(len(lengths))
        for i in range(0, len(order), _BATCH):
            batch = order[i:i + _BATCH]
            valid = columns < lengths[batch, None]
            rows = (starts[batch, None] + columns)[valid]
            optimizer.zero_grad(set_to_none=True)
            scores = net(torch.from_numpy(x[rows])).flatten()
            loss = _listwise_loss(
                scores, torch.from_numpy(positives[batch]), torch.from_numpy(valid)
            )
            loss.backward()
            optimizer.step()
    return net


def fit(examples: Iterable[tuple[np.ndarray, np.ndarray]]) -> ConstellationModel:
    """Consume examples once and return the fixed-recipe scorer described above."""
    x, positives, lengths = _collect(examples)
    mean, scale = _standardize(x)
    previous = torch.get_num_threads()
    try:
        torch.set_num_threads(4)
        with torch.random.fork_rng(devices=[]):
            net = _train(x, positives, lengths)
    finally:
        torch.set_num_threads(previous)
    return ConstellationModel(mean, scale, net)
