"""CPU dual encoder for hashed edit features. No pretrained weights or vocabulary."""

from contextlib import contextmanager
from itertools import chain

import numpy as np
import torch
from torch.nn import functional as F

_BUCKETS, _DIM = 65536, 48
_BATCH, _EPOCHS = 256, 5
_RANKED = 1 + 6  # before, then six negatives
_TEMPERATURE = 0.08


@contextmanager
def _cpu_threads():
    """Avoid excessive OpenMP overhead on large hosts; restore the caller's limit."""
    previous = torch.get_num_threads()
    if previous > 4:
        torch.set_num_threads(4)
    try:
        yield
    finally:
        if previous > 4:
            torch.set_num_threads(previous)


def _embed(features: list[list[int]], table: torch.Tensor) -> torch.Tensor:
    """Sum ragged bags without materializing a vector for every feature occurrence."""
    offsets = np.cumsum([0, *map(len, features)], dtype=np.int32)
    ids = np.fromiter(chain.from_iterable(features), dtype=np.int32, count=offsets[-1])
    sums = F.embedding_bag(
        torch.from_numpy(ids), table, torch.from_numpy(offsets),
        mode="sum", include_last_offset=True,
    )
    return F.normalize(sums, dim=1)


class DirectionModel:
    """Independent query and code tables with a common cosine scoring space."""

    def __init__(self, query: torch.Tensor, code: torch.Tensor):
        self._query = query.detach()
        self._code = code.detach()

    def encode_query(self, features: list[list[int]]) -> np.ndarray:
        """Return one float32 unit vector per query bag."""
        with _cpu_threads():
            return _embed(features, self._query).numpy()

    def encode_code(self, features: list[list[int]]) -> np.ndarray:
        """Return one float32 unit vector per code window bag."""
        with _cpu_threads():
            return _embed(features, self._code).numpy()


def fit(
    pairs: list[tuple[list[int], list[int], list[int], list[list[int]]]],
    directional: bool,
) -> DirectionModel:
    """Fit on (query, before, after, six negatives); only directional sees after."""
    if not pairs:
        raise ValueError("fit requires at least one pair")
    rng = torch.Generator(device="cpu").manual_seed(3840)
    with _cpu_threads():
        # Matched hashes start aligned (including unseen words), then untie.
        initial = torch.randn(_BUCKETS, _DIM, generator=rng, dtype=torch.float32)
        query = torch.nn.Parameter(initial)
        code = torch.nn.Parameter(initial.clone())
        optimizer = torch.optim.Adagrad([query, code], lr=0.25)
        steps = (len(pairs) + _BATCH - 1) // _BATCH
        for _ in range(_EPOCHS):
            order = torch.randperm(len(pairs), generator=rng)
            for indices in order.tensor_split(steps):
                batch = [pairs[i] for i in indices.tolist()]
                windows = []
                for _, before, after, negatives in batch:
                    windows.append(before)
                    windows.extend(negatives)
                    if directional:
                        windows.append(after)

                optimizer.zero_grad(set_to_none=True)
                q = _embed([row[0] for row in batch], query)
                c = _embed(windows, code).view(len(batch), -1, _DIM)
                scores = (q[:, None] * c[:, :_RANKED]).sum(dim=-1)
                target = torch.zeros(len(batch), dtype=torch.long)
                loss = F.cross_entropy(scores / _TEMPERATURE, target)
                if directional:
                    # Rolling a freshly shuffled batch gives a random cycle with
                    # no self-pairs for n > 1. Subtract the control query's
                    # before-after gap to cancel query-independent edit effects.
                    did = ((q - q.roll(1, 0)) * (c[:, 0] - c[:, _RANKED])).sum(dim=-1)
                    loss = loss + F.softplus(-did / _TEMPERATURE).mean()
                loss.backward()
                optimizer.step()
        return DirectionModel(query, code)
