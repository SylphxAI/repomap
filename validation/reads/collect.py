"""Custodian only; never print subjects, paths, upstream diagnostics or IDs."""
import concurrent.futures as cf
import datetime as dt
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
        'GIT_TERMINAL_PROMPT': '0', 'LC_ALL': 'C', 'GIT_ATTR_NOSYSTEM': '1',
        'GIT_NO_REPLACE_OBJECTS': '1', 'GIT_NO_LAZY_FETCH': '1'}


def digest(data):
    return hashlib.sha256(data).hexdigest()


def encode(data):
    return (json.dumps(data, sort_keys=True, separators=(',', ':')) + '\n').encode()


def git(repo, *args, data=None):
    return sp.run(['git', '-c', 'core.hooksPath=/dev/null', '-c', 'fetch.fsckObjects=true',
                   '-c', 'http.followRedirects=false', '-c', 'maintenance.auto=false',
                   '-c', 'core.fsmonitor=false', *args], input=data, cwd=repo,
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


HERE = Path(__file__).resolve().parent
BASE = 'f1ae924b00324149ce53b9a07256b5a65618d17b'
PR = 'c8bd05b5d961421c6562faeefacefbd4ac513a51'
DEV = '4aa3cfef96db8ecb8cc7c7b4c8a4646f9e83ef06'
NAME = re.compile(r'[A-Za-z0-9-]+/[A-Za-z0-9_.-]+')
OID = re.compile(r'[0-9a-f]{40}')
HEX = re.compile(r'[0-9a-f]{64}')
COUNT = 48
LIMIT = 24


def require(ok):
    if not ok:
        raise ValueError('study invariant failed')


def safe_name(name):
    return NAME.fullmatch(name) and name.split('/')[1] not in ('.', '..')


def files_at(repo, parent):
    files = {}
    for item in git(repo, 'ls-tree', '-rz', parent).split(b'\0'):
        if item.startswith(b'100'):
            meta, name = item.split(b'\t', 1)
            path = name.decode()
            if source(path):
                require(not Path(path).is_absolute() and '..' not in Path(path).parts)
                files[path] = meta.split()[2].decode()
    return files


def fetch(repo, name, revision):
    require(safe_name(name) and (revision == 'HEAD' or OID.fullmatch(revision)))
    repo.mkdir()
    git(repo, 'init', '--bare', '--template=')
    url = 'https://github.com/' + name + '.git'
    git(repo, 'fetch', '--depth=61', '--no-tags', '--no-recurse-submodules', url, revision)
    head = git(repo, 'rev-parse', 'FETCH_HEAD').decode().strip()
    require(OID.fullmatch(head) and (revision == 'HEAD' or head == revision))
    return head


def inspect(repo, entry):
    try:
        head = fetch(repo, entry['full_name'], 'HEAD')
        log = git(repo, 'log', '--first-parent', '--format=%ct %at %H %P',
                  '--max-count=60', head).decode().splitlines()
        tasks, seen, left = [], set(), [2, 3]
        for line in log:
            if len(line.split()) != 4:
                continue
            ct, at, sha, parent = line.split()
            if not all(1785542400 <= int(t) < 1798070400 for t in (ct, at)):
                continue
            q = subject(repo, sha)
            if (not 15 <= len(q) <= 180 or len(re.findall(r'\w+', q)) < 3
                    or NOISE.search(q) or not q.isprintable() or q.casefold() in seen):
                continue
            targets = gold(repo, parent, sha)
            multi = int(len(targets) > 1)
            if targets and left[multi]:
                files = files_at(repo, parent)
                require(targets.keys() <= files.keys())
                sizes = git(repo, 'cat-file', '--batch-check=%(objectsize)',
                            data=''.join(x + '\n' for x in files.values()).encode())
                require(sum(map(int, sizes.splitlines())) <= 128 * 1024**2)
                seen.add(q.casefold())
                left[multi] -= 1
                tasks.append(dict(commit=sha, parent=parent, query=digest(q.encode()),
                                  targets=digest(encode(targets)), snapshot=digest(encode(files))))
                if sum(left) == 0:
                    return dict(full_name=entry['full_name'], head=head, tasks=tasks)
        return 'insufficient'
    except (sp.SubprocessError, OSError, UnicodeError, ValueError) as err:
        return type(err).__name__


def frame(lang):
    q = ('is:public fork:false archived:false created:2026-08-01..2026-10-31 '
         'stars:>=4 size:300..5000 language:' + lang)
    response = sp.run(['gh', 'api', '--method', 'GET', 'search/repositories', '-f', 'q=' + q,
                       '-f', 'sort=stars', '-f', 'order=desc', '-f', 'per_page=50'],
                      check=True, capture_output=True, timeout=60)
    keys = ('id', 'full_name', 'language', 'created_at', 'size', 'stargazers_count')
    items = [dict({k: x[k] for k in keys}, owner_id=x['owner']['id'])
             for x in json.loads(response.stdout)['items']
             if x['language'] == lang and not x['fork'] and not x['archived']
             and not x['private'] and not x['disabled'] and x['visibility'] == 'public'
             and x['created_at'][:7] in ('2026-08','2026-09','2026-10') and 300 <= x['size'] <= 5000
             and x['stargazers_count'] >= 4 and safe_name(x['full_name'])]
    return sorted(items, key=lambda a: (-a['stargazers_count'], a['full_name']))


def exclusions():
    def read(rev, path):
        return git(HERE, 'show', rev + ':' + path).decode().splitlines()

    lines = read(DEV, 'scripts/dev_localization.tsv')[1:]
    blocked = {s.split('\t')[0].lower() for s in lines}
    require(len(lines) == 82 and len(blocked) == 7)
    tracked = []
    for rev in (BASE, PR):
        d = {json.loads(s)['repo'].lower() for s in read(rev, 'bench/release-2.0/study-d.jsonl')}
        require(len(d) == 24)
        blocked.update(d)
        for suffix in ('', '-tune'):
            lines = read(rev, 'bench/localization/manifest' + suffix + '.json')
            swe = {item['repo'].lower() for item in json.loads('\n'.join(lines))['items']}
            require(len(swe) == 12)
            blocked.update(swe)
    for rev in (BASE, PR, DEV,
                'bf30095195bae336dd903906f4d25e7a92a44010',
                'c975c6d7abd430a28abcb8d925a994a431e454c0',
                '82c07154d77b3f6e3de74f94f7a3208d7250fb9c',
                'ed374ee0bfa2f0d050976f80217951eef9ce1e45'):
        tree = git(HERE, 'ls-tree', '--full-tree', '-rz', rev)
        blobs = {line.split(b'\t', 1)[0].split()[2] for line in tree.split(b'\0') if b' blob ' in line}
        data = git(HERE, 'cat-file', '--batch', data=b'\n'.join(sorted(blobs)) + b'\n')
        tracked.extend((tree.lower(), data.lower()))
    require(all(safe_name(n) for n in blocked))
    return blocked, b'\n'.join(tracked)


def eligible(pages):
    blocked, tracked = exclusions()
    queues, visited = [], set()
    for page in pages:
        queue = []
        for x in page:
            name = x['full_name'].lower()
            if (x['id'] in visited or name in blocked or name.encode() in tracked or re.search(
                    'mirror|bench|repomap|sylphx|swe[-_]?agent', name)):
                continue
            visited.add(x['id'])
            queue.append(x)
        queues.append(queue[:LIMIT])
    return queues


def collect(root):
    root.mkdir()
    with cf.ThreadPoolExecutor(4) as pool:
        pages = list(pool.map(frame, LANG))
    (root / 'frame.json').write_bytes(encode(pages))
    queues = eligible(pages)
    panel, owners, logins, languages = [], set(), set(), set()
    counts = Counter()
    print('frame', sum(map(len, pages)), 'eligible pool', sum(map(len, queues)), flush=True)
    with cf.ThreadPoolExecutor(8) as pool:
        while any(queues) and len(panel) < COUNT:
            # In each round give every nonempty language one success or exhaust it.
            pending = {i for i, q in enumerate(queues) if q}
            accepted = {}
            while pending:
                batch = [(i, queues[i].pop(0)) for i in sorted(pending)]
                futures = [pool.submit(inspect, root / str(x['id']), x) for i, x in batch]
                for (i, x), future in zip(batch, futures):
                    result = future.result()
                    login = x['full_name'].split('/')[0].lower()
                    if isinstance(result, str):
                        counts[result] += 1
                    elif x['owner_id'] in owners or login in logins:
                        counts['repeat owner'] += 1
                    else:
                        owners.add(x['owner_id'])
                        logins.add(login)
                        accepted[i] = (result, x['id'])
                    if not queues[i] or i in accepted:
                        pending.remove(i)
            for i, (pin, repo_id) in sorted(accepted.items()):
                if len(panel) == COUNT:
                    break
                languages.add(i)
                (root / str(repo_id)).rename(root / f'r{len(panel)+1:02}')
                panel.append(pin)
            print('accepted', len(panel), 'languages', len(languages), dict(counts), flush=True)
    require(len(panel) == COUNT and len(languages) >= 13)
    manifest = encode(dict(panel=panel, frame=digest(encode(pages))))
    (root / 'manifest.json').write_bytes(manifest)
    model = json.loads(git(HERE, 'show', 'ed374ee0bfa2f0d050976f80217951eef9ce1e45:validation/fresh/SEAL.json'))
    seal = dict(study='D+ read plans', manifest_sha256=digest(manifest),
                model_q8_sha256=model['model_q8_sha256'], vocab_sha256=model['vocab_sha256'],
                projects=COUNT, primary_languages=len(languages), owners=COUNT,
                subjects=sum(len(x['tasks']) for x in panel), utc=dt.datetime.now(dt.timezone.utc).isoformat())
    with (HERE / 'SEAL.json').open('xb') as f:
        f.write(encode(seal))
    print('sealed', digest(manifest), flush=True)


if __name__ == '__main__':
    os.umask(0o077)
    try:
        collect(Path(sys.argv[1]).resolve())
    except Exception as exc:
        print('stopped:', type(exc).__name__, flush=True)
        sys.exit(1)
