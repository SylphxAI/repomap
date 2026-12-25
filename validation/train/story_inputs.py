"""Training reports captured at opening, exact pre-fix bytes. Treat upstream data as inert."""

import hashlib
import json
from pathlib import Path
import re
import subprocess
import tempfile

import constellation_inputs
from issue.reports import AUTO, BOT, SKIP
from urllib.parse import unquote
import mosaic_inputs
from story_pins import PINS
from python_dev.panel import SENSITIVE
import training

LINK = re.compile(r'\b(?:fix(?:es|ed)?|close[sd]?|resolve[sd]?)[ :\t]+#(\d{1,7})\b', re.I)
LEAK = re.compile(r'\.(?:go|rs|rb|c|h|py|pyi|js|ts|jsx|tsx|java|cpp|cs|php|lua|kt|jl|v|ex)\b|'
                  r'/(?:blob|pull|commit)/|\b[0-9a-f]{12,}\b|\b(?:pr|pull request|swe[-_ ]?bench|holdout)\b|'
                  r'\bdiff --git\b', re.I)
DROP = re.compile(r'(?:^|[/._-])(?:vendor|third.party|node_modules|external|tests?|testing|testdata|'
                  r'__tests__|fixtures?|specs?|examples?|samples?|benchmarks?|benches|generated|gen|'
                  r'mocks?|dist|obj|docs?|snapshots?)(?:[/._-]|$)|(?:test_|_test\b|Test\.|Tests\.|Spec\.)')


def public(query):
    raw = subprocess.check_output(['curl','-q','-fsSG','--max-time','90','--max-filesize','30000000',
                                   'https://play.clickhouse.com/', '--data-urlencode', 'user=play',
                                   '--data-urlencode','query='+query], stderr=subprocess.DEVNULL)
    for line in raw.splitlines():
        yield json.loads(line)


def merges(repo):
    if not re.fullmatch(r'[\w-]+/[\w.-]+', repo, re.ASCII):
        raise ValueError('bad repo')
    query = ("SELECT merge_commit_sha AS sha, "
             "extractAll(body,'(?i)\\\\b(?:fix(?:es|ed)?|close[sd]?|resolve[sd]?)[ :]+#([0-9]{1,7})\\\\b') AS refs "
             "FROM github_events WHERE event_type='PullRequestEvent' AND action='closed' AND merged=1 "
             f"AND repo_name='{repo}' AND length(refs)=1 AND created_at>='2015-01-01' "
             "ORDER BY sha,refs FORMAT JSONEachRow")
    return {row['sha']:row['refs'] for row in public(query)}


def history(directory, pin, merged):
    """Eligible commit per unique closing reference. Prefer first by committer time."""
    raw = training.git(directory, 'log', '--format=%H %P%x1f%ct %at %an%x1f%B', '-z',
                       '--since=2015-01-01T00:00:00Z', pin, '--')
    links = {}
    for record in raw.split(b'\0'):
        if not record:
            continue
        ids, meta, body = record.decode(errors='replace').split('\x1f', 2)
        commit, *parents = ids.split()
        ct, at, author = meta.split(' ', 2)
        matches = LINK.findall(body) or merged.get(commit, [])
        if (len(matches) != 1 or not parents or len(parents)>2 or BOT.search(author)
                or training.EXCLUDED.search(body) or SENSITIVE.search(body)):
            continue
        number = int(matches[0])
        candidate = (int(ct), commit, min(int(ct), int(at)), parents[0])
        if number>0 and (number not in links or candidate<links[number]):
            links[number] = candidate
    return links


def accepted(row, cutoff):
    if not (0 < row['opened'] < cutoff and 0 < row['edited'] < cutoff
            and row['author'] and not BOT.search(row['author'])):
        return
    q = row['title'] + '\n\n' + row['body']
    if (not row['title'].strip() or len(q.encode()) > 24000 or q.startswith('-')
            or any(training.EXCLUDED.search(t) or SENSITIVE.search(t) or LEAK.search(t)
                   or '\x00' in t for t in (q, unquote(q)))):
        return
    prose = re.sub(r'<!--.*?-->|```.*?```|https?://\S+', '', row['body'], flags=re.S)
    if len(prose.strip()) >= 80 and len(set(re.findall(r'\b[a-zA-Z]{3,}\b', prose.lower())))>=10:
        return q


def reports(repo, links):
    if not re.fullmatch(r'[\w-]+/[\w.-]+', repo, re.ASCII):
        raise ValueError('bad repo')
    found = {}
    # One small, primary key bounded, read-only public GitHub Archive projection per batch.
    for start in range(0,len(links),1000):
        batch = sorted(links)[start:start+1000]
        numbers = ','.join('%d' % n for n in batch)
        query = ("SELECT number, title, body, creator_user_login AS author, "
                 "toUnixTimestamp(created_at) AS opened, toUnixTimestamp(updated_at) AS edited "
                 "FROM github_events WHERE event_type='IssuesEvent' AND action='opened' "
                 f"AND repo_name='{repo}' AND number IN ({numbers}) "
                 "AND created_at>='2015-01-01' AND length(body) BETWEEN 80 AND 24000 "
                 "ORDER BY number,opened,edited,title,body,author LIMIT 1 BY number FORMAT JSONEachRow")
        for row in public(query):
            n = row['number']
            if n not in batch or n in found:
                raise ValueError('unexpected public event')
            if q:=accepted(row,links[n][2]):
                found[n] = q
    return found


def changes(directory, fix, parent, suffixes):
    fields = iter(training.git(directory, 'diff-tree', '-r', '-z', '--no-renames', '--no-ext-diff',
                               '--no-textconv', parent, fix, '--').rstrip(b'\0').split(b'\0'))
    paths = []
    for header in fields:
        if not header:
            break
        p = next(fields).decode()
        if not p.endswith(suffixes) or DROP.search(p) or SKIP.search(p):
            continue
        before, after, old, new, status = header.split()
        if SENSITIVE.search(p) or old == new or status != b'M' or before != b':100644' or after != b'100644':
            return []
        paths.append((p,old,new))
        if len(paths)>8:
            return []
    return paths


def groups(directory, repo, pin, extensions):
    links = history(directory, pin, merges(repo))
    found = reports(repo, links)
    suffixes = tuple('.'+ext for ext in extensions.split(','))
    encoded = tuple(ext.encode() for ext in suffixes)
    cache = {}
    for n in sorted(found, key=links.get):
        _, fix, _, parent = links[n]
        if not (paths := changes(directory, fix, parent, suffixes)):
            continue
        tree, files = constellation_inputs._snapshot(directory, parent, encoded, cache)
        if any(tree.get(p) != old for p, old, _ in paths):
            raise ValueError('wrong parent')
        if len(tree) < 40 or any(b'\0' in files[p] or AUTO.search(files[p]) for p, *_ in paths):
            continue
        # When very large blobs are involved, keep path labels but not ranges.
        ids = dict.fromkeys(oid for _, old, new in paths for oid in (old,new))
        small = mosaic_inputs._sources(directory, ids)
        labels = {p: mosaic_inputs._ranges(directory, old, new, small[old][1])
                  if old in small and new in small else () for p, old, new in paths}
        yield parent, fix, n, files, found[n], labels


def check(extra=()):
    import ast
    from python_dev.panel import ROOTS
    import subject_dev
    here = Path(__file__).resolve().parent
    script = here.parents[1] / 'scripts/dev_localization.py'
    scopes, = (ast.literal_eval(node.value) for node in ast.parse(script.read_text()).body
               if isinstance(node, ast.Assign) and isinstance(node.targets[0], ast.Name)
               and node.targets[0].id == 'SCOPES')
    blocked = set(scopes) | set(ROOTS) | {r for r, *_ in subject_dev.PINS}
    for m in ['issue', 'python_dev']:
        with (here/m/'manifest.jsonl').open() as manifest:
            blocked.update(json.loads(row)['repo'] for row in manifest)
    owners = {r.split('/')[0].casefold() for r in blocked}
    owners.update('astropy django matplotlib mwaskom pallets psf pydata pylint-dev pytest-dev '
                  'scikit-learn sphinx-doc sympy'.split())
    for repo, pin, extensions in (*PINS,*extra):
        owner = repo.split('/')[0].casefold()
        if (not re.fullmatch(r'[\w-]+/[\w-][\w.-]*', repo, re.ASCII)
                or owner in owners or not re.fullmatch('[a-f0-9]{40}',pin)
                or not re.fullmatch(r'[a-z]+(,[a-z]+)*', extensions)):
            raise ValueError('invalid or overlapping story pin')
        owners.add(owner)


def scan(directory, repo, pin, extensions, result):
    digest = hashlib.sha256()
    count = multi = intervals = 0
    for parent, fix, n, files, query, labels in groups(directory, repo, pin, extensions):
        digest.update(json.dumps([repo, parent, fix, n, query, labels],
                                 separators=(',',':'), sort_keys=True).encode()+b'\n')
        count += 1
        multi += len(labels) > 1
        intervals += sum(map(len,labels.values()))
        yield repo, parent, files, [(query,labels)]
    result[repo] = [count, multi, intervals, digest.hexdigest()]


def samples(cache):
    check()
    expected = json.loads(Path(__file__).with_name('story_digest.json').read_bytes())
    result = {}
    for repo, pin, extensions in PINS:
        with tempfile.TemporaryDirectory(dir=cache) as directory:
            training.git(directory, 'init', '-q', '--bare', '--template=')
            training.git(directory, 'fetch', '-q', '--depth=8500', '--no-tags',
                         '--no-recurse-submodules', '--no-auto-maintenance',
                         f'https://github.com/{repo}.git', pin)
            yield from scan(directory, repo, pin, extensions, result)
        if result[repo] != expected.get(repo):
            raise ValueError('training inputs changed')
    if result != expected:
        raise ValueError('training selection changed')
