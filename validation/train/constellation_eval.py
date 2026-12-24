"""Frozen training recipe, then paired native and companion retrieval on open DEV."""

from collections import Counter
import hashlib
import json
from pathlib import Path
import random
import sys
from tempfile import TemporaryDirectory
from time import perf_counter
import traceback

import constellation
import constellation_inputs
import constellation_metrics
import constellation_model
import constellation_pins
from intent_eval import reports, subjects
from python_dev import panel
import subject_dev
import training
from run import capture, dev


PINS = training.PINS + constellation_pins.PINS


def train(root):
    constellation_pins.test_pins()
    owners = {r.split('/')[0].casefold() for r, *_ in PINS}
    banned = set(panel.ROOTS) | set(dev.SCOPES) | {r for r, *_ in subject_dev.PINS}
    dev.require(owners.isdisjoint(r.split('/')[0].casefold() for r in banned), 'train overlap')
    stats = Counter()
    h = hashlib.sha256()
    rng = random.Random(3840)

    def generate():
        last = None
        for repo, base, files, cases in constellation_inputs.samples(root, PINS):
            if repo != last:
                idx = constellation.Index()
                last = repo
                stats['repos'] += 1
                print('training project', stats['repos'], flush=True)
            h.update(json.dumps([repo, base, cases], separators=(',', ':')).encode())
            stats['snapshots'] += 1
            stats['changes'] += len(cases)
            idx.refresh(files)
            for x, y in idx.examples(cases, rng):
                stats['slates'] += 1
                stats['rows'] += len(y)
                yield x, y
        dev.require((stats['repos'], stats['snapshots'], stats['changes']) == (27, 7958, 24580),
                    'training input drift')

    start = perf_counter()
    model = constellation_model.fit(generate())
    return model, dict(stats, input_sha256=h.hexdigest(), model_sha256=model.digest(),
                       total_seconds=perf_counter() - start)


def evaluate(model, binary, stream, n):
    stats = {k: constellation_metrics.Stats() for k in ('files', 'core')}
    counts = Counter()
    for repo, _, files, cases, _ in stream:
        rows = capture(binary, files, cases, paths_only=True)
        start = perf_counter()
        index = constellation.Index()
        index.refresh(files)
        counts['build_ms'] += 1000 * (perf_counter() - start)
        counts['snapshots'] += 1
        for (q, gold), row in zip(cases, rows, strict=True):
            for key, excluded in [('files', set()), ('core', set(row['tests']))]:
                base = [f['path'] for f in row[key]]
                dev.require(not excluded.intersection(base), 'excluded test in control')
                start = perf_counter()
                pred, extras = index.predict(model, base, q, excluded)
                counts[key + '_ms'] += 1000 * (perf_counter() - start)
                dev.require(not excluded.intersection(pred + extras), 'excluded test in candidate')
                if labels := set(gold) - excluded:
                    stats[key].update(repo, labels, base[:10], pred, extras)
                    counts[key + '_swaps'] += len(set(pred).difference(base[:10]))
    result = {k: s.summary() for k, s in stats.items()}
    dev.require(result['files']['queries'] == n, 'count drift')
    result['totals'] = counts
    return result


def main():
    binary = Path(sys.argv[1]).resolve(strict=True)
    result = {}
    with TemporaryDirectory() as scratch:
        root = Path(scratch)
        model, result['train'] = train(root)
        for title, fn, n in [('reports', reports, 82), ('python', panel.samples, 182),
                             ('subjects', subjects, 514)]:
            result[title] = evaluate(model, binary, fn(root), n)
            print(title, n, flush=True)
    (Path(sys.argv[2]) / 'summary.json').write_text(json.dumps(result, indent=2, allow_nan=False) + '\n')


if __name__ == '__main__':
    try:
        main()
    except Exception as e:
        frame = traceback.extract_tb(e.__traceback__)[-1]
        raise SystemExit(f'{type(e).__name__} at {Path(frame.filename).name}:{frame.lineno}') from None
