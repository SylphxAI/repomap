"""Render frozen span predictions as source excerpts; no I/O or model updates."""

from heapq import heappop, heappush
from math import log, log1p


def _learned(row, model):
    """Same scoring, stable ties and top-ten cutoff as train/focus.py."""
    ranked = []
    for r, file in enumerate(row['files'][:10], 1):
        for i, site in enumerate(file['lines'], 1):
            a, b, x = site['start'], site['end'], site['x']
            z = sum(w * (1 if x[k] >= 0 else -1) * log1p(abs(x[k]))
                    for k, w in model['signed_log1p'].items())
            z += model['log_width'] * log(1 + b - a) + model['reciprocal_rank'] / i
            ranked.append((z - log(r), (file['path'], a, b)))
    return [site for _, site in sorted(ranked, key=lambda p: -p[0])[:10]]


def _lines(body):
    # Match Rust str::lines(), including CRLF but not Unicode line separators.
    lines = body.split('\n')
    for i in range(len(lines) - 1):
        lines[i] = lines[i].removesuffix('\r')
    if not lines[-1]:
        lines.pop()
    return lines


def render(row, files, model, cap=2800):
    """Return (text, set of (path, 1-based line)) within cap UTF-8 bytes.

    Pass collect's JSON object, a path -> source string mapping and the span
    submodel. Focus ranges are inclusive suggestions, not edit boundaries.
    Only complete, numbered source lines count as visible.
    """
    source, hints, excerpts = {}, {}, {}
    queue = []
    for rank, (path, a, b) in enumerate(_learned(row, model), 1):
        if path not in files:
            continue
        if path not in source:
            source[path] = _lines(files[path])
        if 1 <= a <= b <= len(source[path]):
            heappush(queue, (rank, rank, path, a, b, 0))

    # Allocate bytes by rank * (distance + 1) from each site. Grow each
    # side only if its preceding line fit. Overlapping windows share bytes.
    while queue and cap > 0:
        cost, rank, path, a, b, side = heappop(queue)
        lines = source[path]
        block = excerpts.get(path, {})
        new = {n: f'{n}: {lines[n - 1]}\n' for n in range(a, b + 1) if n not in block}
        header = '' if path in excerpts else f'\n{path}\n'
        size = len(header.encode()) + sum(len(s.encode()) for s in new.values())
        if size > cap:
            # Even a partial multi-line prediction can ground the reader.
            if a < b:
                for n in range(a, b + 1):
                    heappush(queue, (cost, rank, path, n, n, 0))
            continue
        cap -= size
        if header:
            hints[path] = ''
            excerpts[path] = block
        if not side and new:
            label = str(a) if a == b else f'{a}-{b}'
            # ASCII only: the first hint also needs a terminating newline.
            hint = (', ' if hints[path] else 'Focus: ') + label
            extra = len(hint) + (not hints[path])
            if extra <= cap:
                hints[path] += hint
                cap -= extra
        block.update(new)
        if side <= 0 and a > 1:
            heappush(queue, (cost + rank, rank, path, a - 1, a - 1, -1))
        if side >= 0 and b < len(lines):
            heappush(queue, (cost + rank, rank, path, b + 1, b + 1, 1))

    parts, visible = [], set()
    for path, block in excerpts.items():
        parts.append(f'\n{path}\n')
        if hints[path]:
            parts.append(hints[path] + '\n')
        for n in sorted(block):
            parts.append(block[n])
            visible.add((path, n))
    return ''.join(parts), visible
