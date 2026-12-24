#!/usr/bin/env python3
"""Connected impact benchmark (Python 3.9+).

    python3 bench/oracle/scale.py generate /tmp/scale-3841
    python3 bench/oracle/scale.py run /tmp/scale-3841 target/release/repomap

Cold means a fresh process, not a dropped OS page cache. Only one request is
in flight. Each latency includes request write + flush through response newline;
JSON validation and post-run corpus verification are outside the timer.
"""

import argparse
import hashlib
import json
from pathlib import Path
import subprocess
from time import perf_counter_ns

GROUPS = 500
TEST = 997
FILES = GROUPS * (TEST + 3)


def ts_path(i):
    return 'chain.test.ts' if i == TEST else f'f{i}.ts'


def sources(group):
    # Names intentionally repeat across groups. Each import must bind locally.
    yield ts_path(0), b'export function f0() { return 0; }\n'
    for i in range(1, TEST + 1):
        prev = f'f{i - 1}'
        yield ts_path(i), (
            f'import {{ {prev} }} from "./{prev}";\n'
            f'export function f{i}() {{ return {prev}(); }}\n'
        ).encode()
    yield 'reader.go', (
        f'package g{group}\n'
        f'type Reader interface {{ Read{group}() int }}\n'
    ).encode()
    yield 'store.go', (
        f'package g{group}\n'
        'type Store struct{}\n'
        f'func (s Store) Read{group}() int {{ return {group} }}\n'
    ).encode()


def corpus(root, generate):
    """Hash path NUL bytes NUL in group/source order, not filesystem order."""
    digest = hashlib.sha256()
    if generate:
        root.mkdir(parents=True)
    groups = {f'g{g}' for g in range(GROUPS)}
    if not generate and {p.name for p in root.iterdir()} != groups:
        raise ValueError(f'unexpected or missing group in {root}')
    count = 0
    for g in range(GROUPS):
        directory = root / f'g{g}'
        if generate:
            directory.mkdir()
        elif directory.is_symlink() or len(list(directory.iterdir())) != TEST + 3:
            raise ValueError(f'invalid group {directory}')
        for name, data in sources(g):
            path = directory / name
            if generate:
                with path.open('xb') as f:
                    f.write(data)
            elif path.is_symlink() or not path.is_file() or path.read_bytes() != data:
                raise ValueError(f'invalid source {path}')
            digest.update(f'g{g}/{name}\0'.encode() + data + b'\0')
            count += 1
    if count != FILES:
        raise ValueError(f'expected {FILES} files, got {count}')
    return {'files': count, 'corpus_sha256': digest.hexdigest()}


def ts_answer(group, i):
    def symbol(n):
        line = 1 if n == 0 else 2
        return f'g{group}/{ts_path(n)}:{line}#f{n}'

    return {
        'target': symbol(i), 'callers': [symbol(i + 1)], 'implementors': [],
        'tests': [f'g{group}/{ts_path(TEST)}'], 'files': FILES,
    }


def workload():
    # Hold out the first chain's deepest query for cold start. Spread the
    # other 19 TS queries/group across the chain, including a direct test call.
    timed = []
    for g in range(GROUPS):
        timed.append({
            'target': f'g{g}/reader.go:2#Reader', 'callers': [],
            'implementors': [f'g{g}/store.go:2#Store'], 'tests': [], 'files': FILES,
        })
        timed.append(ts_answer(g, 1 if g == 0 else 0))
        for i in range(1, 18):
            timed.append(ts_answer(g, i * (TEST - 1) // 18 + (g % 51) - 25))
        timed.append(ts_answer(g, TEST - 1))
    # Deterministic interleaving, independent of Python's random implementation.
    timed.sort(key=lambda q: hashlib.sha256(q['target'].encode()).digest())
    return [ts_answer(0, 0), *timed]


def benchmark(root, binary, raw):
    cases = workload()
    requests = [(q['target'] + '\n').encode() for q in cases]
    if len(set(requests)) != 10_001 or len(requests) != 10_001:
        raise ValueError('expected one cold and 10,000 distinct timed requests')
    responses = hashlib.sha256()
    samples = []
    cmd = [binary.resolve(strict=True), 'impact', '--oracle', '--batch', '-C', root]
    cold_start = perf_counter_ns()
    with subprocess.Popen(cmd, stdin=subprocess.PIPE, stdout=subprocess.PIPE) as proc:
        try:
            for i, (query, expected) in enumerate(zip(requests, cases)):
                start = perf_counter_ns() if i else cold_start
                proc.stdin.write(query)
                proc.stdin.flush()
                line = proc.stdout.readline()
                elapsed = perf_counter_ns() - start
                if not line.endswith(b'\n') or json.loads(line) != expected:
                    raise ValueError(f'query {i}: expected {expected}, got {line!r}')
                responses.update(line)
                samples.append(elapsed)
            proc.stdin.close()
            if proc.stdout.read(1):
                raise ValueError('unexpected trailing output')
            status = proc.wait()
            if status:
                raise subprocess.CalledProcessError(status, cmd)
        except BaseException:
            proc.kill()
            raise

    cold, *timed = samples
    ordered = sorted(timed)
    result = {
        **corpus(root, generate=False),
        'script_sha256': hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
        'binary_sha256': hashlib.sha256(binary.read_bytes()).hexdigest(),
        'requests_sha256': hashlib.sha256(b''.join(requests)).hexdigest(),
        'responses_sha256': responses.hexdigest(),
        'validated': len(samples), 'cold_first_answer_ns': cold,
        'timed_queries': len(timed), 'max_ns': ordered[-1],
    }
    # Nearest rank on the timed population only.
    for p in (50, 95, 99):
        result[f'p{p}_ns'] = ordered[(len(timed) * p + 99) // 100 - 1]
    if raw:
        result['timings_ns'] = timed
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    modes = parser.add_subparsers(dest='mode', required=True)
    generate = modes.add_parser('generate', help='create corpus in a new directory')
    generate.add_argument('root', type=Path)
    run = modes.add_parser('run', help='measure and verify the batch CLI')
    run.add_argument('root', type=Path)
    run.add_argument('binary', type=Path)
    run.add_argument('--raw', action='store_true', help='include the 10,000 timed samples')
    args = parser.parse_args()
    if args.mode == 'generate':
        result = corpus(args.root, generate=True)
    else:
        result = benchmark(args.root, args.binary, args.raw)
    print(json.dumps(result, sort_keys=True))


if __name__ == '__main__':
    main()
