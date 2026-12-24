"""Short Git subject transfer. No inference-time access to labels or project ids."""

import argparse
from collections import Counter, defaultdict
import hashlib
import json
from pathlib import Path
from tempfile import TemporaryDirectory

import learn
from run import capture, dev
import subject_dev
import training
import transfer

TRAIN_SHA = '54b873079f596a739583e5530f9c1a8b6bfb37cb8037262010763f3675b2fe23'


def history(binary, snapshots, digest):
    rows = []
    h = hashlib.sha256()
    for repo, base, files, cases in snapshots:
        h.update(json.dumps([repo, base, cases], sort_keys=True).encode())
        for row in capture(binary, files, cases, paths_only=True):
            rows.append(dict(repo=repo, **row))
    dev.require(h.hexdigest() == digest, 'history inputs changed')
    return rows


def diagnostic(binary, scratch):
    tasks = dev.pins()
    dev.require(len(tasks) == 82, 'DEV drift')
    rows = []
    for repo in dev.SCOPES:
        shard = [p for p in tasks if p['repo'] == repo]
        with TemporaryDirectory(dir=scratch) as directory:
            git = dev.fetch(repo, shard, directory)
            for pin in shard:
                files, changed, subject = dev.snapshot(git, pin)
                dev.require(not any(Path(p).name.lower() in subject.lower() for p in changed), 'target filename')
                row, = capture(binary, files, [(subject, dict.fromkeys(changed))], paths_only=True)
                rows.append(dict(repo=repo, **row))
    return rows


def score(rows, models, groups):
    for row in rows:
        counts = groups[row['repo']]
        for key, model in models.items():
            transfer.evaluate(model, [row], counts[key])
        counts['info']['over_ten'] += len(row['gold']) > 10
        counts['info']['graph_signal'] += any('graph_0' in f['x'] for f in row['files'])
        counts['info']['graph_positive'] += any('graph_0' in f['x'] and f['path'] in row['gold']
                                                for f in row['files'])


def summary(groups):
    data = {'projects': len(groups)}
    for key in ('plain', 'graph', 'info'):
        c = Counter()
        for item in groups.values():
            c.update(item[key])
        if key == 'info':
            data[key] = dict(c)
            continue
        s = transfer.summarize(c)
        deltas = [g[key]['model_all10'] - g[key]['base_all10'] for g in groups.values()]
        s.update(project_wins=sum(d > 0 for d in deltas), project_losses=sum(d < 0 for d in deltas))
        data[key] = s
    return data


def fit(rows):
    return dict(plain=transfer.fit(rows), graph=transfer.fit(rows, graph=True))


def bench(models, rows):
    groups = defaultdict(lambda: defaultdict(Counter))
    score(rows, models, groups)
    return summary(groups)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('binary', type=Path)
    parser.add_argument('out', type=Path)
    args = parser.parse_args()
    binary = args.binary.resolve(strict=True)
    subject_dev.check_pins()
    dev.require(not {r.lower() for r, *_ in training.PINS} & {r.lower() for r in dev.SCOPES}, 'overlap')
    with TemporaryDirectory() as tmp:
        scratch = Path(tmp)
        rows = history(binary, training.samples(scratch), TRAIN_SHA)
        print('training captures', len(rows), flush=True)
        groups = defaultdict(lambda: defaultdict(Counter))
        for train_set, valid in learn.folds(rows):
            score(valid, fit(train_set), groups)
        results = dict(oof=summary(groups))
        models = fit(rows)
        (args.out / 'model.json').write_text(json.dumps(models, allow_nan=False, indent=2)+'\n')
        print('open development captures', flush=True)
        results['subject_dev'] = bench(models, history(binary, subject_dev.samples(scratch), subject_dev.EXPECTED_SHA256))
        results['prod_diagnostic'] = bench(models, diagnostic(binary, scratch))
        (args.out / 'summary.json').write_text(json.dumps(results, allow_nan=False, indent=2)+'\n')


if __name__ == '__main__':
    try:
        main()
    except Exception as e:
        import traceback
        frame = traceback.extract_tb(e.__traceback__)[-1]
        raise SystemExit(f'{type(e).__name__} at {Path(frame.filename).name}:{frame.lineno}') from None
