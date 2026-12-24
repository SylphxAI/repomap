"""Capture open training issues and public DEV features, returning only aggregate results."""

import argparse
import os
import json
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory

import learn
from issue import reports
import regions, views
import paired
import transfer
from collections import Counter
import training
sys.path.insert(0, str(Path(__file__).resolve().parents[2] / 'scripts'))
import dev_localization as dev


def capture(binary, files, cases, paths_only=False):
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
        if os.getenv('NATIVE'):
            (Path(home)/'.cache').mkdir()
            (Path(home)/'.cache/sylphx').symlink_to(Path.home()/'.cache/sylphx', target_is_directory=True)
            env.update(NATIVE='1',REPOMAP_EMBED='1')
        if os.getenv('FUSION'):
            env.update(FUSION='1')
        if os.getenv('LENS'):
            env.update(LENS='1')
        if os.getenv('WITNESS'):
            env.update(WITNESS='1')
        raw = dev.run(binary, root, cwd=home, env=env, input=b''.join(requests))
        rows = [json.loads(r) for r in raw.splitlines()]
        dev.require(len(rows) == len(cases), 'wrong response count')
        for row, (q, gold) in zip(rows, cases):
            dev.require(all(h["path"] in files for h in row["files"] + row["raw"]), "bad hit")
            if os.getenv('FUSION'):
                dev.require(all(p in files for mode in row['orders'] for arm in mode for p in arm),'bad path')
            row['files'] = [dict(path=f['path'], x=f['x']) for f in row['files']]
            if os.getenv('LENS'):
                import lens
                row['pool'] = row['raw']
                row['raw'] = row['raw'][:10]
                row['features'] = lens.capture(q, files, row['raw'])
            elif not paths_only:
                row['features'] = regions.capture(q, files, {'raw':row['raw']})
                views.augment(q, files, row['files'])
            elif not os.getenv('WITNESS') and not os.getenv('KEEP_RAW'):
                del row['raw']
            if os.getenv('DIFFUSION'):
                import diffusion
                diffusion.capture(q, files, row)
            del row['positions']
            dev.require(gold.keys() <= files.keys(), 'bad labels')
            row['gold'] = gold
            if os.getenv('NATIVE'):
                row['long'] = len(q.encode())>128 or '\r' in q or '\n' in q
        return rows


def score(rows, model, counts):
    transfer.evaluate(model['files'], rows, counts['paths'])
    for row in rows:
        predicted = regions.predict(model['lines'], row['features'])
        paired.update(counts['spans'], row['raw'], predicted, row['gold'])


def fit(rows):
    return dict(files=transfer.fit(rows), lines=regions.fit([(r['features'],r['gold']) for r in rows]))


def totals():
    return dict(paths=Counter(), spans=Counter())


def summary(counts):
    return dict(paths=transfer.summarize(counts['paths']), spans=counts['spans'])


def train(binary, scratch, out):
    owners = {r.split('/')[0].lower() for r in dev.SCOPES}
    owners.update(r.split('/')[0].lower() for r, *_ in training.PINS)
    rows = []
    for repo, base, files, cases, directory in reports.samples(scratch):
        dev.require(repo.split('/')[0].lower() not in owners, 'training overlap')
        if len(rows) % 25 == 0:
            print('collecting training snapshot', len(rows), flush=True)
        for row in capture(binary, files, cases):
            rows.append(dict(repo=repo, **row))
    dev.require(len(rows) == 472, 'wrong training count')
    counts = totals()
    for train_set, valid in learn.folds(rows):
        score(valid, fit(train_set), counts)
    model = fit(rows)
    (out / 'model.json').write_text(json.dumps(model, indent=2, allow_nan=False))
    return summary(counts), model


def evaluate(binary, scratch, model):
    tasks = dev.pins()
    dev.require(len(tasks) == 82, 'DEV drift')
    data = {'report': totals(), 'subject': totals()}
    for repo, scope in dev.SCOPES.items():
        shard = [p for p in tasks if p['repo'] == repo]
        with TemporaryDirectory(dir=scratch) as directory:
            git = dev.fetch(repo, shard, directory)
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
                score([a], model, data['report'])
                score([b], model, data['subject'])
    return {k: summary(v) for k,v in data.items()}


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
