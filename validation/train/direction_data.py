"""Edit-direction training inputs only. Never check out, execute or log upstream data."""

from collections.abc import Iterator
import hashlib
import json
from pathlib import Path
import re
from tempfile import TemporaryDirectory

import training
from issue import reports
from python_dev.panel import SENSITIVE


Hunk = tuple[int, int, int, int]
Example = tuple[bool, str, str, bytes, bytes, list[Hunk]]
_HEADER = re.compile(rb'^@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@', re.M)


def _hunks(directory, old, new) -> list[Hunk]:
    """Convert Git -U0 ranges to Python line offsets, retaining insertions/deletions."""
    patch = training.git(directory, 'diff', '--text', '--no-ext-diff', '--no-textconv',
                         '-U0', old, new)
    hunks = []
    for a, n, b, m in _HEADER.findall(patch):
        n, m = int(n or 1), int(m or 1)
        # Git already gives the preceding line count for an empty side.
        hunks.append((int(a) - (n > 0), n, int(b) - (m > 0), m))
    if not hunks:
        raise ValueError('missing edit hunks')
    return hunks


def _objects(directory, changes):
    """Resolve paired blob IDs or rev:path specs and size-check before reading content."""
    # NUL-delimited stdin handles arbitrary paths without putting them in argv.
    data = b''.join(ref + b'\0' for pair in changes.values() for ref in pair)
    lines = training.git(directory, 'cat-file', '--batch-check', '-z', data=data).splitlines()
    if len(lines) != 2 * len(changes):
        raise ValueError('incomplete blob metadata')
    blobs = []
    for line in lines:
        match = re.fullmatch(rb'([0-9a-f]{40}) blob (\d+)', line)
        if not match:
            raise ValueError('unexpected blob metadata')
        blobs.append((match[1], int(match[2])))
    for path, (old, a), (new, b) in zip(changes, blobs[::2], blobs[1::2], strict=True):
        yield path, old, new, max(a, b)


def _subjects(directory, pin, suffixes) -> Iterator[Example]:
    """Use each exact first-parent pair, not the shared snapshots of training.groups."""
    for _, subject, changes in training.history(directory, pin, suffixes):
        if len(changes) > 8 or len(subject.encode()) > 500 or SENSITIVE.search(subject):
            continue
        for path, old, new, size in _objects(directory, changes):
            if size > 1 << 20:
                continue
            before, after = (training.git(directory, 'cat-file', 'blob', oid) for oid in (old, new))
            if b'\0' in before or b'\0' in after:
                continue
            try:
                before.decode()
                after.decode()
            except UnicodeDecodeError:
                continue
            yield False, subject, path, before, after, _hunks(directory, old, new)


def _issues(root: Path) -> Iterator[Example]:
    """Replay every approved training report and check the full old-side label projection."""
    raw = reports.MANIFEST.read_bytes()
    reports.require(hashlib.sha256(raw).hexdigest() == reports.MANIFEST_SHA256)
    rows = [json.loads(line) for line in raw.splitlines()]
    pending = {(r['repo'], r['base']): r for r in rows}
    reports.require(len(rows) == len(pending) == 472)
    for repo, base, files, cases, directory in reports.samples(root):
        row = pending.pop((repo, base), None)
        reports.require(row and len(cases) == 1)
        query, labels = cases[0]
        reports.require(reports.digest(query) == row['sha256'] and labels
                        and labels.keys() == row['gold'].keys() and labels.keys() <= files.keys())
        changes = {path: (f'{base}:{path}'.encode(), f"{row['fix']}:{path}".encode())
                   for path in labels}
        for path, old, new, _ in _objects(directory, changes):
            hunks = _hunks(directory, old, new)
            ranges = [(a + 1, a + n) for a, n, _, _ in hunks if n]
            reports.require(ranges == labels[path]
                            and [list(r) for r in ranges] == row['gold'][path])
            after = training.git(directory, 'cat-file', 'blob', new)
            yield True, query, path, files[path], after, hunks
    reports.require(not pending)


def examples(root: Path) -> Iterator[Example]:
    """Stream (is_report, query, path, before, after, hunks) per modified file.

    Hunks are (old_start, old_count, new_start, new_count) on LF-delimited lines,
    zero-based on both sides. History skips commits over eight modified sources
    and files over 1 MiB or not UTF-8 text. Reports use only their pinned policy.
    Use private scratch space; consume to exhaustion and discard partial results
    on failure. Only fresh temporary bare repositories are used.
    """
    root.mkdir(parents=True, exist_ok=True)
    for repo, pin, extensions in training.PINS:
        with TemporaryDirectory(dir=root) as directory:
            training.git(directory, 'init', '-q', '--bare', '--template=')
            training.git(directory, 'fetch', '-q', '--depth=800', '--no-tags',
                         '--no-recurse-submodules', '--no-auto-maintenance',
                         f'https://github.com/{repo}.git', pin)
            suffixes = tuple('.' + ext for ext in extensions.split(','))
            yield from _subjects(directory, pin, suffixes)
    yield from _issues(root)
