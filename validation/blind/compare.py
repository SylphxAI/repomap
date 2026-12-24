"""Run a pre-sealed panel in a trusted custodian directory (Linux)."""
import concurrent.futures as cf
import json
import os
import re
import signal
import subprocess as sp
import sys
import tempfile
import time
from pathlib import Path

from collect import SAFE, digest, encode, git, gold, source, subject
from score import ARMS, score

HERE = Path(__file__).parent


def require(ok):
    if not ok:
        raise ValueError('seal or snapshot mismatch')


def snapshot(repo, parent, root):
    files = {}
    for item in git(repo, 'ls-tree', '-rz', parent).split(b'\0'):
        if item.startswith(b'100'):
            meta, name = item.split(b'\t', 1)
            path = name.decode()
            if source(path):
                require(not Path(path).is_absolute() and '..' not in Path(path).parts)
                files[path] = meta.split()[2]
    data = git(repo, 'cat-file', '--batch', data=b''.join(x + b'\n' for x in files.values()))
    pos = 0
    for path, oid in files.items():
        end = data.index(b'\n', pos)
        sha, kind, size = data[pos:end].split()
        require(sha == oid and kind == b'blob')
        dest = root / path
        dest.parent.mkdir(parents=True, exist_ok=True)
        pos = end + 1
        with dest.open('xb') as f:
            f.write(data[pos:pos + int(size)])
        pos += int(size) + 1
    require(pos == len(data))
    return {path: f'f{i:06}' for i, path in enumerate(sorted(files))}


def interrupt(*_):
    raise TimeoutError()


def session(binary, root, env, query, ids):
    start = time.perf_counter()
    p = sp.Popen([binary, 'mcp', '--root', root], cwd=root.parent, env=env,
                 stdin=sp.PIPE, stdout=sp.PIPE, stderr=sp.DEVNULL)

    def rpc(i, method, params):
        msg = dict(jsonrpc='2.0', method=method, params=params)
        if i:
            msg['id'] = i
        p.stdin.write(encode(msg))
        p.stdin.flush()
        if i:
            for line in p.stdout:
                reply = json.loads(line)
                if reply.get('id') == i:
                    return reply['result']
            raise EOFError()

    def search(i, q):
        args = dict(query=q, limit=100, include_content=False, format='json')
        res = rpc(i, 'tools/call', dict(name='search', arguments=args))
        if res.get('isError'):
            raise RuntimeError('search failed')
        return json.loads(res['content'][0]['text'])['hits']

    def rss():
        status = Path(f'/proc/{p.pid}/status').read_text()
        return int(re.search(r'VmRSS:\s+(\d+)', status)[1]) / 1024

    try:
        signal.alarm(90)
        rpc(1, 'initialize', dict(protocolVersion='2025-06-18', capabilities={},
                                  clientInfo=dict(name='study', version='1')))
        rpc(None, 'notifications/initialized', {})
        search(2, 'initialize application')
        first = (time.perf_counter() - start) * 1000
        times, trials, samples = [], [], [rss()]
        for i in range(3):
            t = time.perf_counter()
            hits = search(i + 3, query)
            times.append((time.perf_counter() - t) * 1000)
            samples.append(rss())
            trials.append([[ids[h['file']], h['start'], h['end']] for h in hits])
        return dict(first_ms=first, trial_ms=times, rss_samples_mib=samples, trials=trials)
    finally:
        signal.alarm(0)
        p.stdin.close()
        try:
            p.wait(timeout=5)
        except sp.TimeoutExpired:
            p.kill()
            p.wait()
        p.stdout.close()


def compare(job):
    n, repo, task, binaries, model = job
    signal.signal(signal.SIGALRM, interrupt)
    parent, sha = task['parent'], task['commit']
    require(git(repo, 'rev-parse', sha + '^').decode().strip() == parent)
    query = subject(repo, sha)
    targets = gold(repo, parent, sha)
    require(digest(query.encode()) == task['query'] and digest(encode(targets)) == task['targets'])
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp) / 'src'
        ids = snapshot(repo, parent, root)
        row = dict(id=f'b{n + 1:03}', repo=f'r{n // 5 + 1:02}', cohort='ABC'[n // 40],
                   gold={ids[k]: v for k, v in targets.items()})
        for arm in (ARMS if n % 2 == 0 else ARMS[::-1]):
            env = dict(SAFE, XDG_CACHE_HOME=str(model), REPOMAP_EMBED='1',
                       REPOMAP_CACHE_DIR=str(Path(tmp) / arm), RAYON_NUM_THREADS='3')
            try:
                row[arm] = session(binaries[arm], root, env, query, ids)
            except Exception as exc:
                row[arm] = dict(error=type(exc).__name__)
    return row


def run(root, prior, candidate, model):
    os.umask(0o077)
    seal = json.loads((HERE / 'SEAL.json').read_bytes())
    manifest = (root / 'manifest.json').read_bytes()
    require(digest(manifest) == seal['manifest_sha256'])
    modeldir = model / 'sylphx/models/potion-code-16M-v2'
    for file, key in [('model.q8', 'model_q8_sha256'), ('vocab.txt', 'vocab_sha256')]:
        require(digest((modeldir / file).read_bytes()) == seal[key])
    binaries = dict(prior=prior, candidate=candidate)
    hashes = re.findall(r'`([0-9a-f]{64})`', (HERE / 'PROTOCOL.md').read_text())
    require([digest(binary.read_bytes()) for binary in binaries.values()] == hashes)
    jobs = []
    for x in json.loads(manifest)['panel']:
        for task in x['tasks']:
            jobs.append((len(jobs), root / str(x['id']), task, binaries, model))
    rows = []
    with (root / 'results.jsonl').open('xb') as out, cf.ProcessPoolExecutor(4) as pool:
        for row in pool.map(compare, jobs):
            out.write(encode(row))
            out.flush()
            rows.append(row)
            if len(rows) % 20 == 0:
                print('pairs recorded', len(rows), flush=True)
    report = score(rows)
    (root / 'aggregate.json').write_bytes(encode(report))
    print('complete', digest((root / 'results.jsonl').read_bytes()), flush=True)


if __name__ == '__main__':
    try:
        run(*(Path(x).resolve() for x in sys.argv[1:]))
    except Exception as exc:
        print('stopped:', type(exc).__name__, flush=True)
        sys.exit(1)
