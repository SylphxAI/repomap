#!/usr/bin/env python3
"""Linux paired cold-start and mounted MCP fleet diagnostic. See baseline.md."""

import argparse
from contextlib import ExitStack
import hashlib
import json
import os
from pathlib import Path
import platform
from statistics import median
import subprocess
import sys
import tempfile
from time import perf_counter_ns

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / 'scripts'))
from bench_search import Mcp

WORKERS = 4
COUNTS = ('files', 'code_files', 'symbols', 'call_edges', 'file_edges')


def corpus(root, files):
    """Linked TypeScript pricing pipelines, with shared dependencies and tests."""
    digest = hashlib.sha256()
    stages = ('subtotal', 'discount', 'shipping', 'insurance', 'tax', 'credit',
              'handling', 'reserve', 'rounding', 'balance', 'invoice', 'total')
    for i in range(files):
        package, module = divmod(i, 32)
        folder = root / 'src' / f'market{package}'
        folder.mkdir(parents=True, exist_ok=True)
        if module == 31:
            name = 'pricing.test.ts'
            body = ''.join(
                f'import {{ total{j} }} from "./plan{j}";\n'
                f'export function checkPlan{j}() {{\n'
                f'  if (total{j}(100, 2) < 0) throw new Error("negative price");\n}}\n'
                for j in range(i - 6, i))
        else:
            name = f'plan{i}.ts'
            body = ''
            previous = 'price * quantity'
            if i:
                dep = i - 1 if module % 5 else max(0, package * 32 - 32)
                path = '.' if dep // 32 == package else f'../market{dep // 32}'
                body = f'import {{ subtotal{dep} }} from "{path}/plan{dep}";\n'
                previous = f'subtotal{dep}(price, quantity)'
            for k, stage in enumerate(stages):
                rate = (i * 13 + k * 7) % 51
                body += (f'\n/** Calculate {stage} in cents for market {package}, plan {i}. */\n'
                         f'export function {stage}{i}(price: number, quantity: number): number {{\n'
                         f'  const amount = {previous};\n'
                         f'  if (quantity <= 0) return 0;\n'
                         f'  return amount + Math.round(amount * {rate} / 10000);\n}}\n')
                previous = f'{stage}{i}(price, quantity)'
        path = folder / name
        path.write_bytes(body.encode())
        digest.update(str(path.relative_to(root)).encode() + b'\0' + body.encode() + b'\0')
    return digest.hexdigest()


def close(client):
    try:
        client.close()
    finally:
        if client.p.poll() is None:
            client.p.kill()
            client.p.wait()
    if client.p.returncode:
        raise RuntimeError(f'MCP exited {client.p.returncode}')


def first_map(stack, binary, root, env, counts):
    start = perf_counter_ns()
    client = Mcp(root, env, binary=binary)
    stack.callback(close, client)
    result = client.call('tools/call', {'name': 'map', 'arguments': {'format': 'json'}})['result']
    elapsed = (perf_counter_ns() - start) / 1e6
    if result.get('isError'):
        raise RuntimeError(result['content'])
    answer = json.loads(result['content'][0]['text'])
    cached = counts['files'] if 'REPOMAP_BASE' in env else 0
    if (any(answer[k] != v for k, v in counts.items()) or not answer['key_symbols']
            or answer['cached'] != cached or answer['parsed'] != counts['files'] - cached):
        raise ValueError('map coverage or cache state mismatch')
    return client.p, elapsed


def mounted_pss(proc, snapshot):
    folder = Path('/proc') / str(proc.pid)
    if not any(row.endswith(' ' + str(snapshot)) for row in (folder / 'maps').read_text().splitlines()):
        raise ValueError('missing snapshot mapping')
    for row in (folder / 'smaps_rollup').read_text().splitlines():
        if row.startswith('Pss:') and int(row.split()[1]) > 0:
            return int(row.split()[1])
    raise ValueError('missing Linux PSS')


def measure(binary, root, tmp, files):
    env = {k: v for k, v in os.environ.items() if not k.startswith('REPOMAP_')}
    env.update(REPOMAP_EMBED='0', REPOMAP_NO_STAR_HINT='1', RAYON_NUM_THREADS='2',
               REPOMAP_CACHE_DIR=str(tmp / 'publisher'))
    cmd = [binary, 'index', root, '--snapshot', tmp / 'snapshots', '--json']
    start = perf_counter_ns()
    stats = json.loads(subprocess.check_output(cmd, env=env, timeout=180))
    publish_ms = (perf_counter_ns() - start) / 1e6
    counts = {k: stats[k] for k in COUNTS}
    if (stats['parsed'] != files or stats['cached'] or stats['model'] or stats['files'] != files
            or stats['code_files'] != files or not all(counts.values())):
        raise ValueError(f'unexpected cold publication: {counts}')
    snapshot = Path(stats['snapshot'])
    with ExitStack() as stack:
        cold = dict(env, REPOMAP_CACHE_DIR=str(tmp / 'cold'))
        _, cold_ms = first_map(stack, binary, root, cold, counts)
    with ExitStack() as stack:
        env['REPOMAP_BASE'] = str(snapshot)
        fleet = [first_map(stack, binary, root, env, counts) for _ in range(WORKERS)]
        memory = [mounted_pss(p, snapshot) for p, _ in fleet]
        if any(p.poll() is not None for p, _ in fleet):
            raise RuntimeError('worker exited during PSS sampling')
    times = [ms for _, ms in fleet]
    return dict(counts=counts, cold_map_ms=cold_ms, publish_ms=publish_ms,
                mounted_map_ms=median(times), fleet_pss_kib=sum(memory),
                snapshot_bytes=snapshot.stat().st_size, worker_ms=times, worker_pss_kib=memory)


def summarize(pairs):
    summary = {}
    for key in ('cold_map_ms', 'publish_ms', 'mounted_map_ms', 'fleet_pss_kib', 'snapshot_bytes'):
        a = [pair['base'][key] for pair in pairs]
        b = [pair['candidate'][key] for pair in pairs]
        ratio = median(y / x for x, y in zip(a, b))
        summary[key] = dict(base=median(a), candidate=median(b), paired_median_ratio=ratio,
                            paired_change_pct=100 * (ratio - 1), no_increase=ratio <= 1)
    return summary


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('base', type=Path)
    parser.add_argument('candidate', type=Path)
    parser.add_argument('--pairs', type=int, default=7)
    parser.add_argument('--files', type=int, default=2048)
    args = parser.parse_args()
    if sys.platform != 'linux' or args.pairs < 1 or args.files < 32:
        parser.error('requires Linux, at least one pair and at least 32 files')
    binaries = dict(base=args.base.resolve(), candidate=args.candidate.resolve())
    hashes = {k: hashlib.sha256(v.read_bytes()).hexdigest() for k, v in binaries.items()}
    pairs = []
    with tempfile.TemporaryDirectory() as work:
        root = Path(work).resolve() / 'pricing'
        digest = corpus(root, args.files)
        expected = None
        for i in range(args.pairs):
            pair = {}
            order = ('base', 'candidate') if i % 2 == 0 else ('candidate', 'base')
            for side in order:
                with tempfile.TemporaryDirectory(dir=work) as tmp:
                    sample = measure(binaries[side], root, Path(tmp), args.files)
                expected = expected or sample['counts']
                if sample['counts'] != expected:
                    raise ValueError('graph coverage changed across samples')
                pair[side] = sample
            pairs.append(pair)
    summary = summarize(pairs)
    print(json.dumps(dict(platform=platform.platform(), python=platform.python_version(),
                          binary_sha256=hashes, corpus_sha256=digest, workers=WORKERS,
                          no_increase=all(row['no_increase'] for row in summary.values()),
                          summary=summary, pairs=pairs), indent=2))


if __name__ == '__main__':
    main()
