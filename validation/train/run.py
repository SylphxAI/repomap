"""Capture history and public DEV features, returning only aggregate results."""

import argparse
import gzip
import hashlib
import json
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory

import learn
from issue import reports
import history
import transfer
from collections import Counter
import training
sys.path.insert(0, str(Path(__file__).resolve().parents[2] / 'scripts'))
import dev_localization as dev


def capture(binary, files, cases):
    with TemporaryDirectory() as home:
        root = Path(home) / 'source'
        for path, data in files.items():
            parts = path.split('/')
            if any(p.lower() in ('', '.', '..', '.git') or '\\' in p for p in parts):
                raise ValueError('unsafe path')
            target = root.joinpath(*parts)
            target.parent.mkdir(parents=True, exist_ok=True)
            with target.open('xb') as f:
                f.write(data)
        requests = [(json.dumps(dict(query=q), ensure_ascii=False) + '\n').encode() for q, _ in cases]
        dev.require(all(len(q) <= 1 << 20 for q in requests), 'request size')
        env = dict(PATH='/usr/bin:/bin', HOME=home, REPOMAP_EMBED='0', RAYON_NUM_THREADS='4')
        raw = dev.run(binary, root, cwd=home, env=env, input=b''.join(requests))
        rows = [json.loads(r) for r in raw.splitlines()]
        dev.require(len(rows) == len(cases), 'wrong response count')
        for row, (_, gold) in zip(rows, cases):
            dev.require(all(h['path'] in files for h in row['files'] + row['raw']), 'bad hit')
            dev.require(gold.keys() <= files.keys(), 'bad labels')
            row['gold'] = gold
        return rows


def emit(stream, repo, row):
    print(json.dumps(dict(repo=repo, **row), allow_nan=False, separators=(',', ':')), file=stream)


def score(data, model):
    counts = Counter()
    with gzip.open(data, 'rt') as stream:
        transfer.evaluate(model, map(json.loads, stream), counts)
    return transfer.summarize(counts)


def train(binary, scratch, out):
    owners = {r.split('/')[0].lower() for r in dev.SCOPES}
    owners.update(r.split('/')[0].lower() for r, *_ in training.PINS)
    rows = []
    for repo, base, files, cases, directory in reports.samples(scratch):
        dev.require(repo.split('/')[0].lower() not in owners, 'training overlap')
        if len(rows) % 25 == 0:
            print('collecting training snapshot', len(rows), flush=True)
        for row in capture(binary, files, cases):
            hits = [dict(path=f['path'], x=f['x']) for f in row['files']]
            history.add(lambda *args: training.git(directory, *args), base, hits)
            rows.append(dict(repo=repo, files=hits, gold=row['gold']))
    dev.require(len(rows) == 472, 'wrong training count')
    counts = Counter()
    for train_set, valid in learn.folds(rows):
        transfer.evaluate(transfer.fit(train_set), valid, counts)
    model = transfer.fit(rows)
    (out / 'model.json').write_text(json.dumps(model, indent=2, allow_nan=False))
    return transfer.summarize(counts), model


def evaluate(binary, scratch, model):
    tasks = dev.pins()
    dev.require(len(tasks) == 82, 'DEV drift')
    data = {'report': scratch / 'report.gz', 'subject': scratch / 'subject.gz'}
    with (gzip.open(data['report'], 'wt', compresslevel=1) as reports,
          gzip.open(data['subject'], 'wt', compresslevel=1) as subjects):
        for repo, scope in dev.SCOPES.items():
            shard = [p for p in tasks if p['repo'] == repo]
            with TemporaryDirectory(dir=scratch) as directory:
                git = dev.fetch(repo, shard, directory, depth=350)
                for pin in shard:
                    files, changed, subject = dev.snapshot(git, pin)
                    before = dev.source_tree(git, pin['parent'], scope)
                    after = dev.source_tree(git, pin['fix'], scope)
                    gold = {p: training.ranges(directory, before[p], after[p]) for p in sorted(changed)}
                    queries = [dev.report(pin, None), subject]
                    for q in queries:
                        dev.require(q and not q.startswith('-') and '\0' not in q, 'unsafe query')
                        dev.require(not any(Path(p).name.lower() in q.lower() for p in gold), 'target filename')
                    a, b = capture(binary, files, [(q, gold) for q in queries])
                    for row in (a, b):
                        history.add(git, pin['parent'], row['files'])
                    emit(reports, repo, a)
                    emit(subjects, repo, b)
    return {k: score(v, model) for k, v in data.items()}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('binary', type=Path)
    parser.add_argument('out', type=Path)
    args = parser.parse_args()
    binary = args.binary.resolve(strict=True)
    dev.require(not {r.lower() for r, *_ in training.PINS} & {r.lower() for r in dev.SCOPES}, 'leakage')
    with TemporaryDirectory() as tmp:
        summary = {}
        summary['oof'], model = train(binary, Path(tmp), args.out)
        print('collecting open DEV', flush=True)
        summary.update(evaluate(binary, Path(tmp), model))
        (args.out / 'summary.json').write_text(json.dumps(summary, indent=2, allow_nan=False) + '\n')


if __name__ == '__main__':
    try:
        main()
    except Exception as e:
        import traceback
        # Never log external inputs, repo paths, query text or raw candidates.
        frame = traceback.extract_tb(e.__traceback__)[-1]
        raise SystemExit(f'{type(e).__name__} at {Path(frame.filename).name}:{frame.lineno}') from None
