"""Custodian only; never print subjects, paths, upstream diagnostics or IDs."""
import concurrent.futures as cf
import hashlib
import json
import os
import re
import subprocess as sp
import sys
from collections import Counter
from pathlib import Path

LANG = ['Python', 'Rust', 'Go', 'TypeScript', 'Java', 'Swift', 'Kotlin', 'C++',
        'C#', 'JavaScript', 'PHP', 'Ruby', 'C', 'Dart', 'Scala', 'Lua']
SOURCE = set('py rs go ts tsx js mjs cjs jsx java swift kt kts cpp cxx cc c h hpp hh cs php rb dart scala lua ex exs ml hs zig vue svelte'.split())
SKIP = re.compile(r'(^|[./_-])(tests?|specs?|__tests__|fixtures?|mocks?|examples?|docs?|vendor|third_party|node_modules|dist|target|build|generated|min|gen|pb|benchmarks?)([./_-]|$)', re.I)
NOISE = re.compile(r'^(test|spec|docs?|deps?|merge|revert|bump|build|ci|chore|release|initial|wip|format)\b|\b(tests?|dependabot|dependencies|password|token|secret|api.key|credential)\b|https?://|[A-Za-z0-9_]{32}', re.I)
SAFE = {'PATH': '/usr/bin:/bin', 'HOME': '/nonexistent', 'GIT_CONFIG_NOSYSTEM': '1',
        'GIT_CONFIG_GLOBAL': '/dev/null', 'GIT_ALLOW_PROTOCOL': 'https',
        'GIT_TERMINAL_PROMPT': '0', 'LC_ALL': 'C', 'GIT_ATTR_NOSYSTEM': '1'}


def digest(data):
    return hashlib.sha256(data).hexdigest()


def encode(data):
    return (json.dumps(data, sort_keys=True, separators=(',', ':')) + '\n').encode()


def git(repo, *args, data=None):
    return sp.run(['git', '-c', 'core.hooksPath=/dev/null', '-c', 'fetch.fsckObjects=true',
                   '-c', 'http.followRedirects=false', *args], input=data, cwd=repo,
                  env=SAFE, capture_output=True, timeout=45, check=True).stdout


def source(path):
    parts = path.split('/')
    return (len(path) < 400 and not any(p.startswith('.') or not p for p in parts)
            and path.isprintable() and '\\' not in path and not SKIP.search(path)
            and path.rpartition('.')[2].lower() in SOURCE and '.' in parts[-1])


def subject(repo, sha):
    return git(repo, 'show', '-s', '--format=%s', sha).decode().strip()


def gold(repo, parent, sha):
    raw = git(repo, 'diff-tree', '--no-renames', '--no-ext-diff', '--no-textconv',
              '-r', '-z', '--raw', '--diff-filter=M', parent, sha).split(b'\0')
    old = {}
    for meta, name in zip(raw[::2], raw[1::2]):
        a, b, x, y, _ = meta.decode().split()
        path = name.decode()
        if a.startswith(':100') and b.startswith('100') and x != y and source(path):
            old[path] = (x, y)
    if not 1 <= len(old) <= 5:
        return {}
    result = {}
    for path, pair in old.items():
        patch = git(repo, 'diff', '--no-ext-diff', '--no-textconv', '-U0', *pair)
        hunks = re.findall(rb'^@@ -(\d+)(?:,(\d+))? \+', patch, re.M)
        if not hunks:
            return {}
        result[path] = [[int(n), int(n) + int(k or 1) - 1] for n, k in hunks if k != b'0']
    return result


def inspect(repo, entry):
    try:
        repo.mkdir()
        git(repo, 'init', '--bare', '--template=')
        url = 'https://github.com/' + entry['full_name'] + '.git'
        git(repo, 'fetch', '--depth=61', '--no-tags', '--no-recurse-submodules', url, 'HEAD')
        log = git(repo, 'rev-list', '--first-parent', '--parents', '--timestamp',
                  '--max-count=60', 'FETCH_HEAD').decode().splitlines()
        tasks, seen, left = [], set(), [2, 3]
        for line in log:
            if len(line.split()) != 3:
                continue
            stamp, sha, parent = line.split()
            if not 1796083200 <= int(stamp) < 1798070400:
                continue
            q = subject(repo, sha)
            if (not 15 <= len(q) <= 180 or len(re.findall(r'\w+', q)) < 3
                    or NOISE.search(q) or not q.isprintable() or q.casefold() in seen):
                continue
            targets = gold(repo, parent, sha)
            multi = int(len(targets) > 1)
            if targets and left[multi]:
                seen.add(q.casefold())
                left[multi] -= 1
                tasks.append(dict(commit=sha, parent=parent, query=digest(q.encode()),
                                  targets=digest(encode(targets)), files=len(targets)))
                if sum(left) == 0:
                    return dict(head=log[0].split()[1], tasks=tasks)
        return 'insufficient'
    except (sp.SubprocessError, OSError, UnicodeError, ValueError) as err:
        return type(err).__name__


def frame(lang):
    q = ('is:public fork:false archived:false created:2026-12-01..2026-12-22 '
         'stars:>=4 size:300..5000 language:' + lang)
    response = sp.run(['gh', 'api', '--method', 'GET', 'search/repositories', '-f', 'q=' + q,
                       '-f', 'sort=stars', '-f', 'order=desc', '-f', 'per_page=50'],
                      check=True, capture_output=True, timeout=45)
    keys = ('id', 'full_name', 'language', 'created_at', 'size', 'stargazers_count')
    items = [{k: item[k] for k in keys} for item in json.loads(response.stdout)['items']
             if item['language'] == lang and not item['fork'] and not item['archived']
             and re.fullmatch(r'[\w-]+/[\w.-]+', item['full_name'], re.ASCII)
             and item['name'] not in ('.', '..')]
    return sorted(items, key=lambda a: (-a['stargazers_count'], a['full_name']))


def collect(root, ledger):
    os.umask(0o077)
    root.mkdir()
    prior = set(re.findall(r'([\w.-]+/[\w.-]+)@', ledger.read_text().lower()))
    if len(prior) != 24:
        raise ValueError('incorrect exclusion ledger')
    with cf.ThreadPoolExecutor(4) as pool:
        pages = list(pool.map(frame, LANG))
    (root / 'frame.json').write_bytes(encode(pages))
    names = {x['full_name'].lower() for page in pages for x in page}
    matches = sp.run(['git', 'grep', '-i', '-F', '-o', '-h', '-f', '-', 'f1ae924b', '--'],
                     input='\n'.join(sorted(names)).encode(), capture_output=True)
    if matches.returncode not in (0, 1):
        raise ValueError('exclusions failed')
    blocked = prior | set(matches.stdout.decode().lower().splitlines())
    eligible = [[x for x in p if x['full_name'].lower() not in blocked and not re.search(
        'mirror|bench|repomap|sylphx|swe[-_]?agent', x['full_name'], re.I)][:12] for p in pages]
    counts = Counter()
    panel, owners = [], set()
    print('frame', len(names), 'eligible pool', sum(map(len, eligible)), flush=True)
    with cf.ThreadPoolExecutor(8) as pool:
        for rank in range(12):
            batch = [p[rank] for p in eligible if len(p) > rank]
            for x, result in zip(batch, pool.map(lambda x: inspect(root / str(x['id']), x), batch)):
                owner = x['full_name'].split('/')[0].lower()
                if isinstance(result, str):
                    counts[result] += 1
                elif owner in owners:
                    counts['repeat owner'] += 1
                else:
                    owners.add(owner)
                    panel.append(dict(**x, **result))
                if len(panel) == 24:
                    break
            print('wave', rank + 1, 'accepted', len(panel), dict(counts), flush=True)
            if len(panel) == 24:
                break
    langs = len(set(x['language'] for x in panel))
    if len(panel) != 24 or langs < 13:
        raise ValueError('unbalanced')
    manifest = encode(dict(panel=panel, frame=digest(encode(pages))))
    (root / 'manifest.json').write_bytes(manifest)
    print('pinned', digest(manifest), 'languages', langs, flush=True)


if __name__ == '__main__':
    collect(Path(sys.argv[1]), Path(sys.argv[2]))
