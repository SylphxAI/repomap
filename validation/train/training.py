"""Collect public first-parent history as inert bytes, never a working tree."""

import pathlib
import re
import subprocess
import tempfile
from itertools import islice, pairwise


# Public GitHub name, immutable release commit (not tag), source suffixes.
PINS = (
    ("FluentValidation/FluentValidation", "c8c6400fa2f467d65669b78804613d44066c1c33", "cs"),
    ("Leaflet/Leaflet", "d15112c9e8ac339f0f74f563959d0423d291308d", "js"),
    ("Seldaek/monolog", "aef6ee73a77a66e404dd6540934a9ef1b3c855b4", "php"),
    ("chartjs/Chart.js", "32c8032e3f8e0c91edfb50cadbd612da88fc26cd", "js,ts"),
    ("fmtlib/fmt", "123913715afeb8a437e6388b4473fcc4753e1c9a", "cc,h"),
    ("google/gson", "29e3d1d2cc0ce4175378e511a87f538561625515", "java"),
    ("google/guava", "5c71d2a15435399fa62508d807d5cc83506f7496", "java"),
    ("junegunn/fzf", "e15cba0c8c7c9dd3388d260cf5b5de7fc044dfbc", "go"),
    ("mockk/mockk", "534b69804485192d19827f4c219bc846eeec6f70", "kt"),
    ("react-hook-form/react-hook-form", "ba87b7809e7859904f724b43393d2e0a450f4278", "ts,tsx"),
    ("rubocop/rubocop", "815dccadbbf373075cf3d42f3fb7365502259b15", "rb"),
    ("starship/starship", "d60519607cdd67b81a84a37471c27abb0fa948a8", "rs"),
    ("tmux/tmux", "549c35b06165f6ae023115eb76f83f2cbf945395", "c,h"),
)

EXCLUDED = re.compile(
    r'cve-|ghsa-|security|exploit|vulnerab|injection|\bxss\b|attack|\brce\b|malicious|'
    r'\bdos\b|buffer overflow|poison|traversal', re.I,
)


def git(directory, *args, data=b''):
    env = dict(PATH='/usr/bin:/bin', HOME='/dev/null', LC_ALL='C',
               GIT_CONFIG_NOSYSTEM='1', GIT_CONFIG_GLOBAL='/dev/null',
               GIT_ATTR_NOSYSTEM='1', GIT_ALLOW_PROTOCOL='https',
               GIT_TERMINAL_PROMPT='0', GIT_NO_REPLACE_OBJECTS='1')
    return subprocess.check_output([
        'git', '--git-dir=.', '-c', 'core.hooksPath=/dev/null', '-c', 'http.followRedirects=false',
        '-c', 'fetch.fsckObjects=true', '-c', 'pack.threads=1', *args,
    ], cwd=directory, env=env, input=data, stderr=subprocess.DEVNULL, timeout=180)


def history(directory, pin, suffixes):
    # Raw NUL-separated paths; parse metadata separately from untrusted names.
    raw = git(directory, 'log', '--first-parent', '--diff-merges=off', '-750',
              '--no-renames', '--no-ext-diff', '--no-textconv', '--no-abbrev',
              '--raw', '-z', '--format=%ct %P%x1f%s', pin)
    fields = iter(raw.rstrip(b'\0').split(b'\0'))
    records = []
    for field in fields:
        if field.lstrip(b'\n').startswith(b':'):
            before, after, old, new, status = field.strip().split()
            path = next(fields).decode()
            if (path.endswith(suffixes) and status == b'M' and old != new
                    and before.startswith(b':100') and after.startswith(b'100')):
                changes[path] = (old, new)
        else:
            changes = {}
            records.append((field, changes))
    if len(records) != 750:
        raise ValueError('incomplete history')
    # The log runs back from the pin. Walk adjacent parent/child records forward.
    for (prior, _), (field, changes) in pairwise(reversed(records)):
        metadata, subject = field.decode().split('\x1f', 1)
        stamp, *parents = metadata.split()
        if len(parents) != 1 or not changes or not subject.strip():
            continue
        if not 1640995200 <= int(stamp) < 1767225600:
            continue
        if not 1640995200 <= int(prior.split(b' ', 1)[0]) < 1767225600:
            continue
        if EXCLUDED.search(subject):
            continue
        yield parents[0], subject, changes


def snapshot(directory, base, suffixes):
    entries = git(directory, 'ls-tree', '-rz', base).split(b'\0')
    tree = {}
    for entry in entries[:-1]:
        info, path = entry.split(b'\t', 1)
        mode, kind, oid = info.split()
        if mode.startswith(b'100') and kind == b'blob' and path.decode().endswith(suffixes):
            tree[path.decode()] = oid
    raw = git(directory, 'cat-file', '--batch', data=b''.join(x + b'\n' for x in tree.values()))
    files = {}
    pos = 0
    for path, oid in tree.items():
        end = raw.index(b'\n', pos)
        actual, kind, size = raw[pos:end].split()
        if actual != oid or kind != b'blob':
            raise ValueError('unexpected batch response')
        pos = end + 1 + int(size)
        if pos >= len(raw) or raw[pos] != 10:
            raise ValueError('incomplete blob')
        files[path] = raw[end + 1:pos]
        pos += 1
    if len(files) > 10000 or sum(map(len, files.values())) > 50000000:
        raise ValueError('oversize snapshot')
    return tree, files


def ranges(directory, old, new):
    patch = git(directory, 'diff', '--text', '--no-ext-diff', '--no-textconv',
                '-U0', old, new)
    result = []
    for start, count in re.findall(rb'^@@ -(\d+)(?:,(\d+))? \+', patch, re.M):
        if count != b'0':
            result.append((int(start), int(start) + int(count or 1) - 1))
    return result


def groups(directory, pin, suffixes):
    candidates = history(directory, pin, suffixes)
    while window := list(islice(candidates, 16)):
        base = window[0][0]
        tree, files = snapshot(directory, base, suffixes)
        cases = []
        for _, subject, changes in window:
            # Never keep partial labels when even one file has drifted.
            if all(tree.get(path) == old for path, (old, _) in changes.items()):
                gold = {p: ranges(directory, *pair) for p, pair in changes.items()}
                cases.append((subject, gold))
        yield base, files, cases


def samples(cache: pathlib.Path):
    """Stream (repo, base SHA, source bytes by path, [(subject, gold)]) in pin order."""
    cache.mkdir(parents=True, exist_ok=True)
    for repo, pin, extensions in PINS:
        with tempfile.TemporaryDirectory(dir=cache) as directory:
            git(directory, 'init', '-q', '--bare', '--template=')
            git(directory, 'fetch', '-q', '--depth=800', '--no-tags', '--no-recurse-submodules',
                '--no-auto-maintenance', f'https://github.com/{repo}.git', pin)
            suffixes = tuple('.' + ext for ext in extensions.split(','))
            for base, files, cases in groups(directory, pin, suffixes):
                yield repo, base, files, cases
