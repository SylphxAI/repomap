"""Per-result highlights, never a second search or an expansion of the read plan."""

from collections import defaultdict
import random

import numpy as np
import torch
from torch import nn

from mosaic_features import encode, F, FEATURES
import ribbons


def pack(x):
    return np.rint(127 * np.clip(x, -1, 1)).astype('int8')


def batches(groups, rng):
    schedule = []
    for bucket, rows in groups.items():
        rng.shuffle(rows)
        n = min(128, 16384 // (1 << bucket))
        schedule.extend(rows[i:i + n] for i in range(0, len(rows), n))
    rng.shuffle(schedule)
    yield from schedule


def loss(model, batch):
    lengths = torch.tensor([len(x) for x, _ in batch])
    m = int(lengths.max())
    data = np.zeros((len(batch), m, F), np.int8)
    labels = torch.zeros((len(batch), m, ribbons.MAX + 3))
    for i, (x, spans) in enumerate(batch):
        data[i, :len(x)] = x
        labels[i, :len(x)] = ribbons.targets(len(x), spans)
    z = model(torch.from_numpy(data).float() / 127, lengths)
    return ribbons.loss(z, labels)


def fit(stream, epochs=5):
    groups = defaultdict(list)
    for x, spans, exposure in stream:
        if not (x.dtype == np.int8 and 0 < len(x) <= 2048 and spans and exposure > 0):
            raise ValueError('bad training sample')
        groups[(len(x) - 1).bit_length()].extend([(x, spans)] * exposure)
    torch.manual_seed(4379)
    model = ribbons.Ribbon()
    model.input = nn.Linear(F, 32)
    opt = torch.optim.AdamW(model.parameters(), lr=.002, weight_decay=.03)
    rng = random.Random(952)
    curve = []
    for epoch in range(epochs):
        if epoch == epochs * 2 // 3:
            opt.param_groups[0]['lr'] *= .25
        total = count = 0
        for batch in batches(groups, rng):
            opt.zero_grad()
            error = loss(model, batch)
            error.backward()
            nn.utils.clip_grad_norm_(model.parameters(), 2., error_if_nonfinite=True)
            opt.step()
            count += len(batch)
            total += error.item() * len(batch)
        curve.append(total / count)
        print('epoch', epoch + 1, count, curve[-1], flush=True)
    return model.eval(), dict(exposures=count, curve=curve)


def best(scores, a, b, taken):
    """One-based, inclusive. Scores indexed by line and width minus one."""
    b = min(len(scores), b)
    if not 1 <= a <= b:
        raise ValueError('no source in result')
    region = scores[a - 1:b].copy()
    widths = region.shape[1]
    region[np.arange(len(region))[:, None] + np.arange(widths) >= len(region)] = -np.inf
    i, w = divmod(int(region.argmax()), widths)
    for s, e in taken:
        if a <= s <= e <= b and e - s < widths:
            region[s - a, e - s] = -np.inf
    if taken and np.isfinite(region).any():
        i, w = divmod(int(region.argmax()), widths)
    result = a + i, a + i + w
    taken.add(result)
    return result


def project(raw, scores):
    taken = defaultdict(set)
    points = []
    for hit in raw:
        path = hit['path']
        a, b = best(scores[path], hit['start'], hit['end'], taken[path])
        points.append(dict(path=path, start=a, end=b))
    return points


@torch.inference_mode()
def predict(model, query, files, raw):
    learned, lexical = {}, {}
    for path in dict.fromkeys(h['path'] for h in raw):
        x = encode(query, path, files[path])
        lexical[path] = sum(x[:, FEATURES.index(key)] * w for key, w in (
            ('rare_mass', 3), ('whole_hits', 1), ('pair', 1), ('quoted', 1),
            ('explicit_line', 3), ('subject_hit', .25), ('precision', .25),
        ))[:, None]
        # Chunk long files with enough margin to reproduce the full dilated network.
        data = torch.from_numpy(pack(x)).float() / 127
        parts = []
        for start in range(0, len(x), 2048):
            left = max(0, start - 32)
            chunk = data[left:start + 2048 + 32]
            z = model(chunk[None], torch.tensor([len(chunk)]))
            parts.append(z[0, start - left:start - left + 2048, :ribbons.MAX].numpy())
        learned[path] = np.concatenate(parts)
    return project(raw, learned), project(raw, lexical)
