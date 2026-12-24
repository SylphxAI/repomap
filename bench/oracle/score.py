#!/usr/bin/env python3
"""Score exact (target, result) pairs. Missing targets still pay every FN."""
import argparse
import collections
import hashlib
import json
from pathlib import Path
import subprocess
import sys


def totals(counts):
    rows = {}
    for key, (tp, fp, fn) in sorted(counts.items()):
        rows[key] = dict(tp=tp, fp=fp, fn=fn,
                         precision=tp / (tp + fp) if tp + fp else None,
                         recall=tp / (tp + fn) if tp + fn else None)
    return rows


def score(binary, root, truth, total):
    raw = truth.read_bytes()
    data = json.loads(raw)
    queries = data.pop('queries')
    targets = [q['target'] for q in queries]
    if len(set(targets)) != len(queries) or not queries:
        raise ValueError(f'empty or duplicate queries: {truth}')
    lines = subprocess.check_output([binary, 'impact', '--oracle', '-C', root, '--batch'],
                                    input=''.join(t + '\n' for t in targets), text=True).splitlines()
    counts = collections.defaultdict(lambda: [0, 0, 0])
    errors = 0
    for q, line in zip(queries, lines, strict=True):
        answer = json.loads(line)
        target = q['target']
        if 'error' in answer:
            errors += 1
            print(json.dumps([data['repo'], target, answer['error']]), file=sys.stderr)
        elif answer['target'] != target:
            raise ValueError(f'wrong target: {line}')
        for key in ('callers', 'cross_file_callers', 'tests', 'implementors'):
            field = 'callers' if key == 'cross_file_callers' else key
            if field not in q:
                continue
            def relevant(row):
                return {v for v in row[field] if field == key or v.rsplit(':', 1)[0] != target.rsplit(':', 1)[0]}
            want = relevant(q)
            got = set() if 'error' in answer else relevant(answer)
            fp, fn = got - want, want - got
            if (fp or fn) and key == field:
                print(json.dumps([data['repo'], target, key, sorted(fp), sorted(fn)]), file=sys.stderr)
            for i, n in enumerate((len(want & got), len(fp), len(fn))):
                counts[key][i] += n
                total[key][i] += n
    return dict(data, queries=len(queries), unresolved=errors, scores=totals(counts),
                truth_sha256=hashlib.sha256(raw).hexdigest())


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('binary', type=Path)
    parser.add_argument('pairs', type=Path, help='tab-separated source root and truth JSON, one pair per line')
    args = parser.parse_args()
    pairs = [line.split('\t')[:2] for line in args.pairs.read_text().splitlines()]
    total = collections.defaultdict(lambda: [0, 0, 0])
    runs = [score(args.binary.resolve(), Path(root), Path(truth), total) for root, truth in pairs]
    print(json.dumps(dict(binary_sha256=hashlib.sha256(args.binary.read_bytes()).hexdigest(),
                          queries=sum(r['queries'] for r in runs), unresolved=sum(r['unresolved'] for r in runs),
                          micro=totals(total), runs=runs), indent=2))


if __name__ == '__main__':
    main()
