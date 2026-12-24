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

from collect import HERE, SAFE, digest, encode, files_at, git, gold, require, subject
from score import score


def snapshot(repo, parent, root, expected):
    files = files_at(repo, parent)
    require(digest(encode(files)) == expected)
    data = git(repo, 'cat-file', '--batch', data=b''.join(x.encode() + b'\n' for x in files.values()))
    pos = 0
    for path, oid in files.items():
        end = data.index(b'\n', pos)
        sha, kind, size = data[pos:end].split()
        require(sha.decode() == oid and kind == b'blob')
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


TRAIN = HERE.parent / 'train'
sys.path.insert(0, str(TRAIN))
import budget, lens


def weights():
    data = (TRAIN / 'results/51567104721/model.json').read_bytes()
    require(digest(data) == 'b3a311cb9ca8c8d7e5bfee8cd3467c8cfcee1a9abbcd0cd85fb55c5d01b9b1d4')
    return json.loads(data)


def revise(root, ids, query, hits, model):
    pool = [dict(path=h['file'], start=h['start'], end=h['end'],
                 owner=(a['line'], a['end']) if (a := h['symbol']) else None) for h in hits]
    raw = pool[:10]
    require(all(h['path'] in ids and 1 <= h['start'] <= h['end'] for h in pool))
    files = {path: (root / path).read_bytes() for path in dict.fromkeys(h['path'] for h in raw)}
    plan = budget.predict(model, lens.capture(query, files, raw), raw, pool)
    require([h['path'] for h in plan] == [h['path'] for h in raw])
    require(all(1 <= h['start'] <= h['end'] for h in plan))
    require(sum(h['end']-h['start']+1 for h in plan) <= sum(h['end']-h['start']+1 for h in raw))
    return [[ids[h['path']], h['start'], h['end']] for h in plan + pool[10:]]


def session(binary, root, env, query, ids, model):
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
        planned, client, batches = [], [], []
        for i in range(3):
            t = time.perf_counter()
            hits = search(i + 3, query)
            times.append((time.perf_counter() - t) * 1000)
            samples.append(rss())
            trial = [[ids[h['file']], h['start'], h['end']] for h in hits]
            require(len(trial) <= 100 and all(type(x) is int or x is None
                                             for _, a, b in trial for x in (a, b)))
            trials.append(trial)
            batches.append(hits)
        # Run only after all three search samples. Do not feed the plan back to search.
        prior = dict(first_ms=first, trial_ms=times, rss_samples_mib=samples, trials=trials)
        try:
            for hits in batches:
                t = time.perf_counter()
                planned.append(revise(root, ids, query, hits, model))
                client.append((time.perf_counter() - t) * 1000)
            candidate = dict(prior, trials=planned, client_ms=client)
        except Exception as exc:
            candidate = dict(error=type(exc).__name__)
        return prior, candidate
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
    n, repo, task, binary, model, line_model = job
    signal.signal(signal.SIGALRM, interrupt)
    parent, sha = task['parent'], task['commit']
    require(git(repo, 'rev-parse', sha + '^').decode().strip() == parent)
    query = subject(repo, sha)
    targets = gold(repo, parent, sha)
    require(digest(query.encode()) == task['query'] and digest(encode(targets)) == task['targets'])
    with tempfile.TemporaryDirectory(prefix='.mcp-', dir=HERE) as tmp:
        root = Path(tmp) / 'src'
        ids = snapshot(repo, parent, root, task['snapshot'])
        row = dict(id=f'b{n + 1:03}', repo=f'r{n // 5 + 1:02}', cohort='ABC'[n // 80],
                   gold={ids[k]: v for k, v in targets.items()})
        env = dict(SAFE, GIT_CEILING_DIRECTORIES=tmp, TMPDIR=tmp,
                   XDG_CACHE_HOME=str(model), REPOMAP_EMBED='1',
                   REPOMAP_CACHE_DIR=str(Path(tmp) / 'shared'), RAYON_NUM_THREADS='3')
        try:
            row['prior'], row['candidate'] = session(binary, root, env, query, ids, line_model)
        except Exception as exc:
            row['prior'] = row['candidate'] = dict(error=type(exc).__name__)
    return row


def run(root, binary, model, rebuilt=None):
    os.umask(0o077)
    seal = json.loads((HERE / 'SEAL.json').read_bytes())
    manifest = (root / 'manifest.json').read_bytes()
    require(digest(manifest) == seal['manifest_sha256'])
    modeldir = model / 'sylphx/models/potion-code-16M-v2'
    for file, key in [('model.q8', 'model_q8_sha256'), ('vocab.txt', 'vocab_sha256')]:
        require(digest((modeldir / file).read_bytes()) == seal[key])
    line_model = weights()
    hashes = re.findall(r'`([0-9a-f]{64})`', (HERE / 'PROTOCOL.md').read_text())
    actual = [digest(binary.read_bytes())]
    require(len(hashes) == 1)
    if rebuilt is not None:
        require((HERE / 'RETIRED.md').is_file())
        hashes = rebuilt.read_text().split()
    require(actual == hashes)
    with (root / 'executables.sha256').open('x') as stamp:
        stamp.write('\n'.join(actual) + '\n')
    jobs = []
    for x in json.loads(manifest)['panel']:
        for task in x['tasks']:
            jobs.append((len(jobs), root / f'r{len(jobs)//5+1:02}', task, binary, model, line_model))
    require(len(jobs) == 240)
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
        require(len(sys.argv) in (4, 5))
        run(*(Path(x).resolve() for x in sys.argv[1:]))
    except Exception as exc:
        print('stopped:', type(exc).__name__, flush=True)
        sys.exit(1)
