"""Training-only first-parent multi-file examples. Never execute or log upstream data."""

from pathlib import Path
import re
from tempfile import TemporaryDirectory

import training
from python_dev.panel import SENSITIVE


_LIMIT = 6500
_PAGE = 128
_MAX_AGE = 128
_MIN_GAP = 8
_REGULAR = {b'100644', b'100755'}
_SHA = re.compile(rb'[a-f0-9]{40}')


def _eligible(subject):
    return (0 < len(subject) <= 500 and subject.strip() and subject.isprintable()
            and not subject.lstrip().startswith('-') and '@' not in subject and '://' not in subject
            and not training.EXCLUDED.search(subject) and not SENSITIVE.search(subject))


def _page(raw, children, suffixes):
    """One newest-first page. Every raw header consumes one *opaque* NUL path."""
    if not raw.endswith(b'\0'):
        raise ValueError('truncated history')
    fields = iter(re.finditer(rb'([^\0]*)\0', raw))
    rows = []
    for match in fields:
        field = match[1].lstrip(b'\n')
        if field.startswith(b':'):
            record = field.split()
            path = next(fields, None)
            if not rows or len(record) != 5 or path is None or not path[1]:
                raise ValueError('invalid diff record')
            before, after, old, new, status = record
            if (status == b'M' and before[1:] in _REGULAR and after in _REGULAR
                    and old != new and path[1].endswith(suffixes) and len(changes) <= 10):
                # Keep the 11th to reject the whole example, never truncate gold.
                changes[path[1].decode()] = old
        else:
            oid, sep, title = field.partition(b' ')
            if not sep or len(rows) >= len(children) or oid != children[len(rows)]:
                raise ValueError('unexpected commit order')
            try:
                subject = title.decode()
            except UnicodeDecodeError:
                subject = ''
            changes = {}
            rows.append((subject, changes))
    if len(rows) != len(children):
        raise ValueError('incomplete history')
    return rows


def _history(directory, pin, suffixes):
    # Count parent edges, not eligible examples. The last ID supplies a base,
    # even when the history ends at a root or a shallow boundary.
    chain = training.git(directory, 'rev-list', '--first-parent', f'-{_LIMIT + 1}',
                         pin, '--').splitlines()
    if not chain or chain[0] != pin.encode() or not all(map(_SHA.fullmatch, chain)):
        raise ValueError('unexpected first-parent chain')
    n = len(chain) - 1
    for end in range(n, 0, -_PAGE):
        start = max(0, end - _PAGE)
        raw = training.git(directory, 'log', '--first-parent', '--diff-merges=first-parent',
                           '--no-renames', '--no-ext-diff', '--no-textconv', '--no-abbrev',
                           '--raw', '-z', '--format=%H %s', f'-{end - start}', chain[start], '--')
        rows = _page(raw, chain[start:end], suffixes)
        del raw
        for i, (subject, changes) in enumerate(reversed(rows), n - end):
            if 2 <= len(changes) <= 10 and _eligible(subject):
                yield i, chain[n - i].decode(), subject, changes


def _snapshot(directory, base, suffixes, blobs):
    """Preflight source sizes; read only blobs absent from the previous snapshot."""
    tree, sizes = {}, {}
    total = 0
    for entry in training.git(directory, 'ls-tree', '-rzl', base).split(b'\0')[:-1]:
        header, name = entry.split(b'\t', 1)
        mode, kind, oid, size = header.split()
        if mode not in _REGULAR or kind != b'blob' or not name.endswith(suffixes):
            continue
        path = name.decode()
        if '\\' in path or any(p in ('', '.', '..', '.git') for p in path.lower().split('/')):
            raise ValueError('unsafe path')
        total += int(size)
        if len(tree) >= 10000 or total > 50000000:
            raise ValueError('oversize snapshot')
        tree[path] = oid
        sizes[oid] = int(size)

    missing = {oid: size for oid, size in sizes.items() if oid not in blobs}
    if missing:
        raw = training.git(directory, 'cat-file', '--batch', data=b''.join(x + b'\n' for x in missing))
        pos = 0
        for oid, size in missing.items():
            header = oid + b' blob %d\n' % size
            if not raw.startswith(header, pos):
                raise ValueError('unexpected blob header')
            pos += len(header)
            blobs[oid] = raw[pos:pos + size]
            pos += size
            if raw[pos:pos + 1] != b'\n':
                raise ValueError('incomplete blob')
            pos += 1
        if pos != len(raw):
            raise ValueError('extra blob data')
    for oid in blobs.keys() - sizes.keys():
        del blobs[oid]
    return tree, {path: blobs[oid] for path, oid in tree.items()}


def _groups(directory, pin, suffixes):
    blobs, cases, tree = {}, [], {}
    start = -_MAX_AGE
    for i, parent, subject, changes in _history(directory, pin, suffixes):
        # Use the same ancestor until target drift or expiry. Rate-limit new
        # snapshots in churn-heavy sequences, dropping whole cases on conflict.
        age = i - start
        if age >= _MAX_AGE or any(tree.get(p) != old for p, old in changes.items()):
            if age < _MIN_GAP:
                continue
            if cases:
                yield base, files, cases
            start, base, cases = i, parent, []
            tree, files = _snapshot(directory, base, suffixes, blobs)
            if any(tree.get(p) != old for p, old in changes.items()):
                raise ValueError('unexpected parent tree')
        if all(b'\0' not in files[p] for p in changes):
            cases.append((subject, tuple(changes)))
    if cases:
        yield base, files, cases


def samples(cache: Path, pins=training.PINS):
    """Yield (repo, base SHA, path -> bytes, [(subject, tuple of paths)]) for approved training pins."""
    cache.mkdir(parents=True, exist_ok=True)
    for repo, pin, extensions in pins:
        if (not re.fullmatch(r'[\w-]+/[\w-][\w.-]*', repo, re.ASCII)
                or not _SHA.fullmatch(pin.encode())
                or not re.fullmatch(r'[a-z]+(,[a-z]+)*', extensions)):
            raise ValueError('invalid training pin')
        suffixes = tuple(b'.' + ext.encode() for ext in extensions.split(','))
        with TemporaryDirectory(dir=cache) as directory:
            training.git(directory, 'init', '-q', '--bare', '--template=')
            training.git(directory, 'fetch', '-q', f'--depth={_LIMIT + 1}', '--no-tags',
                         '--no-recurse-submodules', '--no-auto-maintenance',
                         f'https://github.com/{repo}.git', pin)
            for base, files, cases in _groups(directory, pin, suffixes):
                yield repo, base, files, cases
