"""Paired launch, warm MCP and independent private memory on a pinned checkout.
Linux uses smaps_rollup. Other platforms require psutil and private memory access. No query overlap is claimed for the memory test.
"""
import argparse
import concurrent.futures
import json
import os
from pathlib import Path
import platform
from statistics import median
import subprocess
import tempfile
import time

from bench_pair import Mcp, SUITE, digest, verify


def private_bytes(pid):
    if platform.system() == 'Linux':
        rows = Path(f'/proc/{pid}/smaps_rollup').read_text().splitlines()
        return 1024 * sum(int(l.split()[1]) for l in rows if l.startswith(('Private_Clean:', 'Private_Dirty:')))
    import psutil
    return psutil.Process(pid).memory_full_info().uss


def main():
    p = argparse.ArgumentParser(description=__doc__)
    for key in ('old', 'new', 'corpus', 'out'):
        p.add_argument(key, type=Path)
    p.add_argument('--repo', default='django')
    p.add_argument('--fleet', type=int, default=64)
    p.add_argument('--iterations', type=int, default=12)
    a = p.parse_args()
    spec = next(r for r in json.loads((SUITE/'repos.json').read_text()) if r['name'] == a.repo)
    repo = (a.corpus/a.repo).resolve()
    verify(repo, spec['revision'])
    src = repo / spec.get('benchmark_root', '.')
    labels = (SUITE/'annotations'/(a.repo+'.json')).read_bytes()
    queries = [q['query'] for q in json.loads(labels)]
    data = dict(host=platform.platform(), spec=spec, annotations=digest(labels), threads=4,
                protocol='Independent CLI process with OS page cache, MCP round trip, private resident USS after queries',
                runs={})
    with tempfile.TemporaryDirectory() as d:
        arms = {}
        for key, binary in [('v1', a.old), ('local', a.new), ('mounted', a.new)]:
            binary = binary.resolve()
            env = {k: v for k, v in os.environ.items() if not k.startswith('REPOMAP_')}
            env.update(REPOMAP_EMBED='1', RAYON_NUM_THREADS='4', REPOMAP_CACHE_DIR=str(Path(d)/key))
            extra = ['--snapshot', d] if key == 'mounted' else []
            start = time.perf_counter()
            result = json.loads(subprocess.check_output([binary, 'index', src, '--json', *extra], env=env))
            if not (result['model'] == 'potion-code-16M-v2' and result['files']):
                raise AssertionError
            row = dict(build_ms=(time.perf_counter()-start)*1000, files=result['files'], sha256=digest(binary.read_bytes()),
                       cold_ms=[], warm_ms=[], answers=[])
            if extra:
                env['REPOMAP_BASE'] = result['snapshot']
                row['snapshot'] = Path(result['snapshot']).name
            arms[key] = binary, env
            data['runs'][key] = row
        for i in range(a.iterations):
            key_order = list(arms)
            for k in key_order[i % 3:] + key_order[:i % 3]:
                binary, env = arms[k]
                start = time.perf_counter()
                payload = subprocess.check_output([binary, 'search', queries[i % len(queries)], '-C', src, '--json'], env=env)
                data['runs'][k]['cold_ms'].append((time.perf_counter()-start)*1000)
                if not (json.loads(payload)['hits']):
                    raise AssertionError
        # The publisher can prepare a checkout-local receipt. An empty
        # consumer cache pays both validation costs, even on the same host.
        binary, env = arms['mounted']
        transfers = data['runs']['mounted']['transfer_ms'] = []
        for i in range(3):
            consumer = dict(env, REPOMAP_CACHE_DIR=str(Path(d)/f'consumer-{i}'))
            cmd = [binary, 'search', queries[i % len(queries)], '-C', src, '--json']
            start = time.perf_counter()
            payload = subprocess.check_output(cmd, env=consumer)
            transfers.append((time.perf_counter()-start)*1000)
            if not (json.loads(payload)['hits'] == json.loads(subprocess.check_output(cmd, env=env))['hits']):
                raise AssertionError
        for k, (binary, env) in arms.items():
            row = data['runs'][k]
            client = Mcp(src, env, binary)
            try:
                client.search(queries[0])
                for q in queries*4:
                    elapsed, hits = client.search(q)
                    row['warm_ms'].append(elapsed)
                    row['answers'].append(digest(json.dumps(hits, sort_keys=True).encode()))
            finally:
                client.close()
            row.update(cold_median=median(row['cold_ms']), warm_median=median(row['warm_ms']))
            print(k, row['cold_median'], row['warm_median'], flush=True)
            a.out.write_text(json.dumps(data, indent=2))
        if not (data['runs']['local']['answers'] == data['runs']['mounted']['answers']):
            raise AssertionError('mounted answers diverged')
        for k in ['v1', 'mounted']:
            binary, env = arms[k]
            clients = []
            try:
                def start_client(i):
                    c = Mcp(src, env, binary)
                    clients.append(c)
                    if not (c.search(queries[i % len(queries)])[1]):
                        raise AssertionError
                with concurrent.futures.ThreadPoolExecutor(max_workers=4) as pool:
                    list(pool.map(start_client, range(a.fleet)))
                    list(pool.map(lambda c: c.search(queries[0]), clients))
                samples = [private_bytes(c.p.pid) for c in clients]
                if not (len(samples) == a.fleet and all(x > 0 for x in samples)):
                    raise AssertionError
                data['runs'][k].update(uss_bytes=samples, uss_total=sum(samples))
                print(k, len(samples), 'USS MiB', sum(samples)/2**20, flush=True)
                a.out.write_text(json.dumps(data, indent=2))
            finally:
                for c in clients:
                    c.close()
    verify(repo, spec['revision'])


if __name__ == '__main__':
    main()
