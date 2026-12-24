"""Open Python development inputs. Treat every byte from upstream as inert data."""

import hashlib
import json
from pathlib import Path
import re
import tempfile
from urllib.parse import unquote

from issue import reports
from issue.reports import require
import training


MANIFEST = Path(__file__).with_name('manifest.jsonl')
MANIFEST_SHA256 = 'd95e2191475c966c60c72446045fd66c5084c41d0d0a6c95e0928c6a4afe93c2'
# Only library/application roots are in scope for labels, never for retrieval.
ROOTS = {
    'beetbox/beets': ('beets/', 'beetsplug/'),
    'conan-io/conan': ('conan/', 'conans/'),
    'kivy/kivy': ('kivy/',),
    'napari/napari': ('napari/', 'src/napari/', 'src/napari_builtins/'),
    'nicolargo/glances': ('glances/',),
    'pdm-project/pdm': ('src/pdm/', 'pdm/'),
    'pyinstaller/pyinstaller': ('PyInstaller/',),
    'python-poetry/poetry': ('src/poetry/', 'poetry/'),
    'spyder-ide/spyder': ('spyder/',),
    'streamlink/streamlink': ('src/streamlink/', 'src/streamlink_cli/'),
    'tox-dev/tox': ('src/tox/', 'tox/'),
    'treeverse/dvc': ('dvc/',),
}
REFERENCE = re.compile(r'\b(?:fix(?:es|ed)?|close[sd]?|resolve[sd]?)[ :\t]+#(\d{1,6})\b', re.I)
SENSITIVE = re.compile(
    r'email|e-mail|user[ _-]?name|personal information|telemetry|tracking|confidential|'
    r'keychain|sensitive|[a-z0-9._-]+@github|(?:\btoken|_token)|(?:\b|_)auth|'
    r'privacy|personal data|private|credential|secret|password|passwd|passphrase|api[ _-]?key|'
    r'access[ _-]?token|bearer|authenticat|authoriz|oauth|cookie|encrypt|decrypt|certificate|'
    r'\b(?:ssh|tls|ssl|csrf|pii|jwt|gdpr|ddos|ssrf|rce|cve|ghsa|token|keyring|auth)\b|'
    r'\b[\w.+-]+@[\w.-]+\.[a-z]{2,}|(?:/home/|[/\\]users[/\\])|'
    r'\b(?:\d{1,3}\.){3}\d{1,3}\b|://[^/\s]+@|\b(?:gh[pousr]_|github_pat_)', re.I)
LEAK = re.compile(r'\.py|pull[ _-]?request|\bPRs?\b|\bdiff --git\b|\b(?:SWE[-_ ]?bench|holdout)\b', re.I)
EXTRA_SKIP = re.compile(r'test|fixture|mock|bench|stub|_pb2|_vendor|(?:^|/)_?(?:data|resources|'
                        r'templates?|migrations|demos?|contrib|bundled|extern|tools|scripts|ci|'
                        r'build|assets|playground|tutorials?)(?:/|\.)', re.I)
NON_SOURCE = re.compile(rb'generated (?:from|automatically)|generated[- ]code|machine[- ]generated|'
                        rb'do not modify|\b(?:class Test\w*\(|def test_|import pytest|import unittest)', re.I)


def history(directory, pin):
    raw = training.git(directory, 'log', '--no-merges', '--format=%H %P %ct %at %an%x1f%B',
                       '-z', pin)
    seen = set()
    for record in raw.split(b'\0'):
        if not record:
            continue
        head, msg = record.decode(errors='replace').split('\x1f', 1)
        fields = head.split(' ', 4)
        refs = REFERENCE.findall(msg)
        if len(fields) != 5 or len(refs) != 1 or len(fields[1]) != 40:
            continue
        fix, base, ct, at, author = fields
        n = int(refs[0])
        if (n and n not in seen and not reports.BOT.search(author)
                and not training.EXCLUDED.search(msg) and not SENSITIVE.search(msg)):
            seen.add(n)
            yield n, dict(fix=fix, base=base, cutoff=min(int(ct), int(at)))


def query(item, cutoff):
    q = reports.query(item, cutoff)
    if q and not q.startswith('-') and '\0' not in q:
        expanded = unquote(q)
        if not (LEAK.search(expanded) or SENSITIVE.search(expanded)
                or reports.LEAK.search(expanded) or training.EXCLUDED.search(expanded)):
            return q


def production(repo, path):
    return (path.startswith(ROOTS[repo]) and reports.eligible(path, '.py')
            and not EXTRA_SKIP.search(path) and not SENSITIVE.search(path)
            and not training.EXCLUDED.search(path))


def gold(directory, row):
    # Keep issue.reports' conservative whole-fix policy. Additional checks may
    # reject an entire example but never trim individual labels from a fix.
    labels = reports.gold(directory, row, '.py')
    if labels and all(production(row['repo'], path) for path in labels):
        for path in labels:
            for version in ('base', 'fix'):
                blob = training.git(directory, 'cat-file', 'blob', row[version] + ':' + path)
                if NON_SOURCE.search(blob) or reports.AUTO.search(blob):
                    return
        return labels


def snapshot(directory, row):
    _, files = training.snapshot(directory, row['base'], ('.py',))
    if len(files) < 180 or sum(production(row['repo'], p) for p in files) < 70:
        return
    for path in files:
        require('\\' not in path and all(p not in ('', '.', '..', '.git')
                                         for p in path.lower().split('/')))
    return files


def fetch(directory, repo, pin):
    require(repo in ROOTS and re.fullmatch('[a-f0-9]{40}', pin))
    training.git(directory, 'init', '-q', '--bare', '--template=')
    training.git(directory, 'fetch', '-q', '--depth=6000', '--no-tags',
                 '--no-recurse-submodules', '--no-auto-maintenance',
                 f'https://github.com/{repo}.git', pin)


def metadata(item, q, labels):
    return dict(opened=reports.stamp(item['createdAt']), sha256=reports.digest(q),
                gold_sha256=reports.digest(json.dumps(labels, sort_keys=True)))


def collect(directory, repo, pin, limit=40):
    candidates = dict(history(directory, pin))
    used = set()
    for n, item in reports.reports(repo, list(candidates)[:500]):
        row = dict(repo=repo, pin=pin, issue=n, **candidates[n])
        q = query(item, row['cutoff'])
        if not q or row['base'] in used:
            continue
        labels = gold(directory, row)
        if labels and (files := snapshot(directory, row)) and labels.keys() <= files.keys():
            used.add(row['base'])
            yield dict(**row, **metadata(item, q, labels))
            if len(used) == limit:
                break


def groups():
    raw = MANIFEST.read_bytes()
    require(hashlib.sha256(raw).hexdigest() == MANIFEST_SHA256)
    grouped = {}
    for line in raw.splitlines():
        row = json.loads(line)
        grouped.setdefault(row['repo'], []).append(row)
    require(grouped.keys() == ROOTS.keys())
    return grouped


def replay(directory, repo, rows):
    candidates = dict(history(directory, rows[0]['pin']))
    issues = dict(reports.reports(repo, [r['issue'] for r in rows]))
    for row in rows:
        n = row['issue']
        require(n in issues and n in candidates and row['pin'] == rows[0]['pin'])
        require(all(row[k] == v for k, v in candidates[n].items()))
        q = query(issues[n], row['cutoff'])
        labels = gold(directory, row)
        require(q and labels)
        require(all(row[k] == v for k, v in metadata(issues[n], q, labels).items()))
        files = snapshot(directory, row)
        require(files and labels.keys() <= files.keys())
        yield repo, row['base'], files, [(q, labels)], directory


def samples(cache: Path):
    """Stream one exact pre-fix tree and query per tuple, as in issue.reports.samples."""
    cache.mkdir(parents=True, exist_ok=True)
    for repo, rows in groups().items():
        with tempfile.TemporaryDirectory(dir=cache) as directory:
            fetch(directory, repo, rows[0]['pin'])
            yield from replay(directory, repo, rows)
