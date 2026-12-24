#!/usr/bin/env python3
"""Public DEV only. Default: verify all pins and snapshots, no search.

Python 3.10+, git, and authenticated gh (one public issue GET per task unless
--reports DIR supplies the exact UTF-8 bytes under each SHA-256 filename).
CI: repeat --bin LABEL=/absolute/path/to/repomap for paired comparisons.
JSONL: one row per fix. Compare alternatives within query type, not pooled;
report is primary, subject is a shorter, retrospective query. Gold = all
modified files in the scoped production tree. Add test, example and doc context only from parent. No partial output on failure.
"""

import argparse
import csv
import hashlib
import io
import json
import re
import subprocess
from pathlib import Path
from tempfile import TemporaryDirectory


# Mature projects, production paths only. No build, checkout or test execution.
SCOPES = {
    'TypeStrong/typedoc': r'src/(?!test/).+\.tsx?',
    'asciidoctor/asciidoctor': r'lib/.+\.rb',
    'dompdf/dompdf': r'(?:lib/Cpdf|src/.+)\.php',
    'htop-dev/htop': r'[^.].*\.[ch]',
    'javalin/javalin': r'javalin/src/main/.+\.(?:kt|java)',
    'jhy/jsoup': r'src/main/java[^/]*/(?!org/jsoup/examples/).+\.java',
    'sharkdp/hyperfine': r'src/.+\.rs',
}
CLOSES = re.compile(r'\b(?:fix(?:es|ed)?|close[sd]?|resolve[sd]?)[ :]+#(\d+)\b', re.I)


def require(ok, message):
    if not ok:
        raise ValueError(message)


def pins():
    with Path(__file__).with_suffix('.tsv').open(encoding='ascii') as f:
        rows = list(csv.DictReader(f, delimiter='\t'))
    for row in rows:
        require(row['repo'] in SCOPES and row['issue'].isdigit(), 'bad issue')
        for field, size in [('parent', 40), ('fix', 40), ('report_sha256', 64)]:
            require(re.fullmatch('[a-f0-9]{%d}' % size, row[field]), 'bad pin')
    require(len({(p['repo'], p['issue']) for p in rows}) == len(rows), 'duplicate issue')
    for field in ('parent', 'fix', 'report_sha256'):
        require(len({p[field] for p in rows}) == len(rows), 'duplicate ' + field)
    return rows


def run(*args, **kwargs):
    # Never include arguments, raw payloads or diagnostics in CI logs.
    try:
        return subprocess.check_output(args, stderr=subprocess.DEVNULL, timeout=180, **kwargs)
    except (OSError, subprocess.SubprocessError):
        raise ValueError(f'{Path(args[0]).name} failed') from None


def report(pin, reports):
    digest = pin['report_sha256']
    if reports:
        data = (reports / digest).read_bytes()
    else:
        url = f"repos/{pin['repo']}/issues/{pin['issue']}"
        issue = json.loads(run('gh', 'api', '--hostname', 'github.com', url, '--jq', '{title,body}'))
        text = issue['title'].strip() + '\n\n' + issue['body'].strip()
        data = text.replace('\r\n', '\n').encode('utf-8')
    require(hashlib.sha256(data).hexdigest() == digest, 'report changed')
    return data.decode('utf-8')


def fetch(repo, tasks, directory, *, depth=2):
    env = dict(PATH='/usr/bin:/bin', HOME=directory, GIT_CONFIG_NOSYSTEM='1',
               GIT_CONFIG_GLOBAL='/dev/null', GIT_TERMINAL_PROMPT='0')

    def git(*args, **kwargs):
        return run('git', '-c', 'core.hooksPath=/dev/null', *args, cwd=directory, env=env, **kwargs)

    git('init', '--bare', '--template=', '-q')
    git('-c', 'fetch.fsckObjects=true', 'fetch', '--quiet', '--no-tags', f'--depth={depth}',
        '--no-recurse-submodules', f'https://github.com/{repo}.git', *(p['fix'] for p in tasks))
    return git


def source_tree(git, commit, scope):
    files = {}
    for entry in git('ls-tree', '-rz', commit).split(b'\0')[:-1]:
        meta, name = entry.split(b'\t', 1)
        path = name.decode('utf-8')
        if re.fullmatch(scope, path):
            mode, kind, oid = meta.split()
            require(kind == b'blob' and mode in (b'100644', b'100755'), 'not regular source')
            require(all(re.fullmatch(r'[A-Za-z0-9_][A-Za-z0-9_.-]*', part)
                        for part in path.split('/')), 'unsafe path')
            files[path] = oid
    return files


def contexts(git, commit):
    out = {}
    for entry in git('ls-tree', '-rz', commit).split(b'\0')[:-1]:
        meta, name = entry.split(b'\t', 1)
        mode, kind, oid = meta.split()
        if kind != b'blob' or mode not in (b'100644', b'100755'):
            continue
        path = name.decode('utf-8')
        parts = path.split('/')
        if not all(re.fullmatch(r'[A-Za-z0-9_][A-Za-z0-9_.-]*', part) for part in parts):
            continue
        if {'vendor', 'node_modules', 'third_party', 'target', 'generated', 'fixtures'} & set(parts):
            continue
        if re.search(r'(?i)\.(?:tsx?|js|rb|php|c|h|java|kt|rs|md|adoc)$', path) and (
            {'test', 'tests', 'spec', 'docs', 'examples', 'example'} & set(parts)
            or parts[-1].lower().startswith('readme.')
        ):
            out[path] = oid
    return out


def snapshot(git, pin):
    parent, fix = pin['parent'], pin['fix']
    headers, message = git('cat-file', 'commit', fix).decode().split('\n\n', 1)
    require(re.findall(r'^parent (\w+)$', headers, re.M) == [parent], 'wrong parent or merge')
    require(CLOSES.findall(message) == [pin['issue']], 'wrong issue linkage')
    scope = SCOPES[pin['repo']]
    before = source_tree(git, parent, scope)
    after = source_tree(git, fix, scope)
    require(before.keys() == after.keys(), 'source added, removed or renamed')
    gold = {p for p in before if before[p] != after[p]}
    require(1 <= len(gold) <= 5, 'unexpected target count')
    # Only the parent blobs enter the search space. No patches, git metadata,
    # links, configuration, executable bits, smudge filters or submodules.
    before.update(contexts(git, parent))
    batch = io.BytesIO(git('cat-file', '--batch', input=b'\n'.join(before.values()) + b'\n'))
    files = {}
    for path, oid in before.items():
        actual, kind, size = batch.readline().split()
        require(actual == oid and kind == b'blob', 'bad source blob')
        files[path] = batch.read(int(size))
        require(b'\0' not in files[path] and batch.read(1) == b'\n', 'invalid plain file')
    return files, gold, message.splitlines()[0].strip()


def score(hits, gold, files):
    require(isinstance(hits, list) and len(hits) <= 100, 'bad hit list')
    ranked = list(dict.fromkeys(hit['file'] for hit in hits))
    require(all(p in files for p in ranked), 'unknown search hit')
    ranks = [i for i, p in enumerate(ranked[:10], 1) if p in gold]
    scores = {'rr10': 1 / ranks[0] if ranks else 0}
    for k in (1, 3, 5, 10):
        count = sum(i <= k for i in ranks)
        scores[f'acc{k}'] = int(count > 0)
        scores[f'recall{k}'] = count / len(gold)
        scores[f'all{k}'] = int(count == len(gold))
    return scores


def search(binary, query, files, gold):
    # Trusted local binaries only. Each sees a fresh identical source-only tree.
    with TemporaryDirectory() as home:
        root = Path(home) / 'srcroot'
        for path, data in files.items():
            dst = root / path
            dst.parent.mkdir(parents=True, exist_ok=True)
            dst.write_bytes(data)
        env = dict(PATH='/usr/bin:/bin', HOME=home, REPOMAP_EMBED='0')
        result = json.loads(run(binary, 'search', query, '--limit', '100', '--json', '-C', root,
                                cwd=root, env=env))
        require(result['query'] == query, 'query changed')
        return score(result['hits'], gold, files)


def evaluate(tasks, binaries, reports):
    repo = tasks[0]['repo']
    with TemporaryDirectory() as directory:
        git = fetch(repo, tasks, directory)
        for pin in tasks:
            task = f"{repo}#{pin['issue']}"
            try:
                files, gold, subject = snapshot(git, pin)
                queries = {'report': report(pin, reports), 'subject': subject}
                row = dict(task=task, files=len(files), targets=len(gold))
                for kind, query in queries.items():
                    require(query and not query.startswith('-') and '\0' not in query, 'unsafe query')
                    require(not any(Path(p).name.lower() in query.lower() for p in gold), 'target filename')
                    row[kind + '_chars'] = len(query)
                    if binaries:
                        row[kind] = {k: search(b, query, files, gold) for k, b in binaries.items()}
                yield row
            except (OSError, ValueError, KeyError, TypeError, IndexError) as e:
                raise SystemExit(f'{task}: {e if type(e) is ValueError else type(e).__name__}') from None


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument('--repo', choices=SCOPES, help='single project shard; default all')
    parser.add_argument('--reports', type=Path, help='read-only local report directory instead of gh')
    parser.add_argument('--bin', action='append', metavar='LABEL=PATH', default=[], help='trusted CI binary')
    args = parser.parse_args()
    binaries = {}
    for spec in args.bin:
        label, sep, path = spec.partition('=')
        if not (sep and re.fullmatch(r'[\w.-]+', label) and label not in binaries and Path(path).is_file()):
            parser.error('expected unique LABEL=PATH')
        binaries[label] = Path(path).resolve()
    tasks = pins()
    rows = []
    for repo in [args.repo] if args.repo else SCOPES:
        shard = [p for p in tasks if p['repo'] == repo]
        rows.extend(evaluate(shard, binaries, args.reports))
    for row in rows:
        print(json.dumps(row, separators=(',', ':')))


if __name__ == '__main__':
    main()
