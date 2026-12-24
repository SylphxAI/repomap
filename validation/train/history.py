"""Snapshot-local change evidence for transfer.py. No query or label inputs.

Walk at most 250 non-merge commits from base (inclusive), across all parents,
in Git's default log order. Age is position, not wall time: clock skew and
branch interleaving matter. Count regular-file adds and modifications (root
and shallow boundaries excluded), not links, gitlinks, deletions or type changes. Match exact path
bytes; renames start new paths and reuse of a name can conflate histories.

The caller supplies git(*args) -> bytes, raising on failure, in an
isolated local repository without grafts or lazy fetch. No checkout needed.
The commit bound does not bound stdout bytes for a single huge diff.
"""
from itertools import combinations
from math import sqrt
import re


_LIMIT = 250
_REGULAR = {b'100644', b'100755'}


def _changes(data, index):
    # --raw -z --no-renames: each metadata field consumes exactly one path.
    # Only strip Git's formatting LFs outside path fields. Even a literal
    # marker or raw header is legal as a filename. Avoid splitting all stdout.
    if data and not data.endswith(b'\0'):
        raise ValueError('truncated history')
    fields = (m[0][:-1] for m in re.finditer(rb'[^\0]+\0', data))
    hits = None
    for field in fields:
        record = field.lstrip(b'\n')
        if not record:
            continue
        if record == b'C':
            if hits is not None:
                yield width, sorted(hits)
            width, hits = 0, set()
            continue
        parts = record.split()
        path = next(fields, None)
        if hits is None or not record.startswith(b':') or len(parts) != 5 or path is None:
            raise ValueError('invalid history record')
        old, new, _, _, status = parts
        if (new in _REGULAR and status in (b'A', b'M') and
                (old == b':000000' or old[1:] in _REGULAR)):
            width += 1
            if path in index:
                hits.add(index[path])
    if hits is not None:
        yield width, sorted(hits)


def add(git, base, files):
    """Mutate files in retrieval order, returning None. Paths are repo-relative
    UTF-8 (surrogateescape) or bytes. x gets h_count (touches), h_recent (last
    touch weight), h_heat (sum of weights), h_leaders (reciprocal-rank mean
    affinity to the first five excluding self). Weight halves every 50 commits.

    history[j] is symmetric co-change affinity to files[j], zero on diagonal.
    Shared weight is discounted by sqrt(other regular paths touched), skipping
    batches over 64 paths, then normalized by the geometric mean of the two
    heats plus one pseudo-touch each. Unseen files have all-zero evidence.
    """
    if not isinstance(base, str) or not re.fullmatch('[0-9a-fA-F]{40}', base):
        raise ValueError('expected full base SHA-1')
    if not files:
        return
    index = {}
    for i, f in enumerate(files):
        path = f['path']
        index[path if isinstance(path, bytes) else path.encode('utf-8', 'surrogateescape')] = i
    if len(index) != len(files):
        raise ValueError('duplicate candidate path')

    data = git('--no-replace-objects', 'log', f'--max-count={_LIMIT}', '--no-merges',
               '--min-parents=1', '--raw', '-z', '--format=%x00C%x00', '--no-abbrev',
               '--no-renames', '--no-relative', '--no-color', '--no-decorate',
               '--no-notes', '--no-show-signature', '--no-ext-diff', '--no-textconv',
               base, '--')
    n = len(files)
    count, recent, heat = [0] * n, [0.] * n, [0.] * n
    pairs = [[0.] * n for _ in files]
    for age, (width, hits) in enumerate(_changes(data, index)):
        weight = 2 ** (-age / 50.)
        for i in hits:
            count[i] += 1
            recent[i] = max(recent[i], weight)
            heat[i] += weight
        if len(hits) >= 2 and width <= 64:
            share = weight / sqrt(width - 1)
            for i, j in combinations(hits, 2):
                pairs[i][j] += share

    leaders = range(min(5, n))
    for i, row in enumerate(pairs):
        for j in range(i + 1, n):
            row[j] /= sqrt((1 + heat[i]) * (1 + heat[j]))
            pairs[j][i] = row[j]
        votes = sum(1 / (j + 1) for j in leaders if j != i)
        affinity = sum(row[j] / (j + 1) for j in leaders)
        files[i]['history'] = row
        files[i]['x'].update(h_count=count[i], h_recent=recent[i], h_heat=heat[i],
                             h_leaders=affinity / votes if votes else 0.)
