"""Training-only old-side edit labels. Never execute or log upstream data."""

from itertools import islice
from pathlib import Path
import re
from tempfile import TemporaryDirectory

import constellation_inputs as history
import constellation_pins
import training


PINS = training.PINS + constellation_pins.PINS
_LIMIT = 6500
_PAGE = 128
_MAX_FILES = 5000
_MAX_BYTES = 256 * 1024
_MAX_LINES = 2048
_DIFF = ('--no-ext-diff', '--no-textconv', '--no-renames', '--no-color')
_RECORD = re.compile(rb':([0-7]{6}) ([0-7]{6}) ([a-f0-9]{40}) ([a-f0-9]{40}) ([ADMT])')
_HUNK = re.compile(rb'^@@ -(\d+)(?:,(\d+))? \+\d+(?:,\d+)? @@', re.M)


def _page(raw, children, suffixes):
    """Validate newest-first log order; consume paths as opaque NUL fields."""
    if not raw.endswith(b'\0'):
        raise ValueError('truncated history')
    fields = iter(raw[:-1].split(b'\0'))
    rows = []
    for field in fields:
        field = field.lstrip(b'\n')
        if field.startswith(b':'):
            record = _RECORD.fullmatch(field)
            name = next(fields, None)
            if not rows or not record or not name:
                raise ValueError('invalid diff record')
            before, after, old, new, status = record.groups()
            if (status == b'M' and before in history._REGULAR and after in history._REGULAR
                    and old != new and name.endswith(suffixes) and len(changes) <= 10):
                path = name.decode()
                if '\\' in path or any(p in ('', '.', '..', '.git') for p in path.lower().split('/')):
                    raise ValueError('unsafe path')
                # Preserve the eleventh target to reject the whole commit.
                changes.append((path, old, new))
        else:
            oid, sep, title = field.partition(b' ')
            if not sep or len(rows) >= len(children) or oid != children[len(rows)]:
                raise ValueError('unexpected commit order')
            try:
                subject = title.decode()
            except UnicodeDecodeError:
                subject = ''
            changes = []
            rows.append((subject, changes))
    if len(rows) != len(children):
        raise ValueError('incomplete history')
    for subject, changes in reversed(rows):
        if 1 <= len(changes) <= 10 and history._eligible(subject):
            for path, old, new in changes:
                yield subject, path, old, new


def _changes(directory, pin, suffixes):
    chain = training.git(directory, 'rev-list', '--first-parent', f'-{_LIMIT + 1}',
                         pin, '--').splitlines()
    if (not 1 <= len(chain) <= _LIMIT + 1 or chain[0] != pin.encode()
            or not all(map(history._SHA.fullmatch, chain))):
        raise ValueError('unexpected first-parent chain')
    # The last commit supplies context only, including at a shallow boundary.
    for end in range(len(chain) - 1, 0, -_PAGE):
        start = max(0, end - _PAGE)
        raw = training.git(directory, 'log', '--first-parent', '--diff-merges=first-parent',
                           *_DIFF, '--no-abbrev', '--raw', '-z', '--format=%H %s',
                           f'-{end - start}', chain[start], '--')
        yield from _page(raw, chain[start:end], suffixes)


def _sources(directory, ids):
    """Preflight sizes before reading at most one batch of distinct old blobs."""
    data = b''.join(oid + b'\n' for oid in ids)
    headers = training.git(directory, 'cat-file', '--batch-check', data=data).splitlines(keepends=True)
    sizes = {}
    for oid, header in zip(ids, headers, strict=True):
        match = re.fullmatch(oid + rb' blob (\d+)\n', header)
        if not match:
            raise ValueError('unexpected blob header')
        size = int(match[1])
        if 0 < size <= _MAX_BYTES:
            sizes[oid] = size
    if not sizes:
        return {}
    data = b''.join(oid + b'\n' for oid in sizes)
    raw = training.git(directory, 'cat-file', '--batch', data=data)
    pos, sources = 0, {}
    for oid, size in sizes.items():
        header = oid + b' blob %d\n' % size
        if not raw.startswith(header, pos):
            raise ValueError('unexpected blob header')
        pos += len(header)
        text = raw[pos:pos + size]
        pos += size
        if raw[pos:pos + 1] != b'\n':
            raise ValueError('incomplete blob')
        pos += 1
        lines = text.count(b'\n') + (not text.endswith(b'\n'))
        if b'\0' not in text and lines <= _MAX_LINES:
            sources[oid] = text, lines
    if pos != len(raw):
        raise ValueError('extra blob data')
    return sources


def _ranges(directory, old, new, lines):
    # Only verified object IDs enter argv. No path quoting or patch path parsing.
    patch = training.git(directory, 'diff', *_DIFF, '-U0', '--full-index', old, new, '--')
    if not patch.startswith(b'diff --git a/' + old + b' b/' + new + b'\n'):
        raise ValueError('unexpected blob diff')
    if b'\0' in patch or b'\nBinary files ' in patch:
        return ()
    hunks = _HUNK.findall(patch)
    if not hunks or len(hunks) != patch.count(b'\n@@ '):
        raise ValueError('invalid hunks')
    ranges = []
    for start, count in hunks:
        if count == b'0':
            continue
        first = int(start)
        last = first + int(count or 1) - 1
        if not 1 <= first <= last <= lines or (ranges and first <= ranges[-1][1]):
            raise ValueError('invalid old range')
        ranges.append((first, last))
    return tuple(ranges)


def _files(directory, pin, suffixes):
    changes = _changes(directory, pin, suffixes)
    while batch := list(islice(changes, _PAGE)):
        sources = _sources(directory, dict.fromkeys(old for _, _, old, _ in batch))
        for subject, path, old, new in batch:
            if old in sources:
                text, lines = sources[old]
                ranges = _ranges(directory, old, new, lines)
                if ranges:
                    yield subject, path, text, ranges


def samples(cache: Path, pins=PINS):
    """Yield (repo, subject, path, parent bytes, inclusive 1-based old ranges).

    Use only approved training pins. Take the first 5,000 usable files per pin,
    oldest edge first and in Git raw order within each edge. Discard on error.
    """
    cache.mkdir(parents=True, exist_ok=True)
    seen = set()
    for repo, pin, extensions in pins:
        if (not re.fullmatch(r'[\w-]+/[\w-][\w.-]*', repo, re.ASCII)
                or repo.casefold() in seen or not history._SHA.fullmatch(pin.encode())
                or not re.fullmatch(r'[a-z]+(,[a-z]+)*', extensions)):
            raise ValueError('invalid training pin')
        seen.add(repo.casefold())
        suffixes = tuple(b'.' + ext.encode() for ext in extensions.split(','))
        with TemporaryDirectory(dir=cache) as directory:
            training.git(directory, 'init', '-q', '--bare', '--template=')
            training.git(directory, 'fetch', '-q', f'--depth={_LIMIT + 1}', '--no-tags',
                         '--no-recurse-submodules', '--no-auto-maintenance',
                         f'https://github.com/{repo}.git', pin)
            for sample in islice(_files(directory, pin, suffixes), _MAX_FILES):
                yield repo, *sample
