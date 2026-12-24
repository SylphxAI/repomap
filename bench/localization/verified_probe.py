"""Full paired Verified replay. Never forward rows, queries, paths or exceptions."""
from collections import Counter
from hashlib import sha256
import json
import math
import os
from pathlib import Path
import sys
import tempfile

import localize

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / 'release-2.0'))
from replay import score as release_score

MANIFEST = HERE / 'manifest.json'
PIN = '921eccc57720b23d7b012c609a9067ddd73956c95b2a104c909a89fe7309b445'
SHARDS, SIZE = 25, 20
METHODS = ['repomap', 'main']
METRICS = ('top1', 'hit5', 'hit10', 'all1', 'all5', 'all10', 'multi10', 'raw10',
           'line5', 'line', 'exact', 'ndcg')
FIELDS = ('baseline', 'candidate', 'wins', 'ties', 'losses')


def evaluate(result, gold):
    # Preserve the historical span capture and check the suffix-based runner's
    # receipt. Use only exact repository-relative paths for release metrics.
    spans = result['spans']
    assert isinstance(spans, list) and len(spans) <= 100
    for path, start, end in spans:
        assert isinstance(path, str) and path
        assert type(start) is type(end) is int and 1 <= start <= end
    assert all(result[k] == v for k, v in localize.score(gold, spans).items())
    for key in ('index_ms', 'ready_ms', 'query_ms'):
        assert math.isfinite(result[key]) and result[key] >= 0
    paths = sorted(gold)
    files = {path: i for i, path in enumerate(localize.rank_files(spans), 1)}
    ranks = [files.get(path) for path in paths]
    hits = [[i, paths.index(path), a, b] for i, (path, a, b) in enumerate(spans[:10], 1) if path in gold]
    ranges = [gold[path] for path in paths]
    metrics = release_score({'ranks': ranks, 'hits': hits}, ranges)
    metrics['line5'] = release_score({'ranks': ranks, 'hits': [h for h in hits if h[0] <= 5]}, ranges)['line']
    for k in (5, 10):
        metrics[f'hit{k}'] = any(r is not None and r <= k for r in ranks)
    metrics['multi10'] = metrics['all10']
    return metrics


def aggregate(manifest, data, index):
    items = localize.selection(manifest)
    assert len(items) == manifest['instances'] == SHARDS * SIZE and 0 <= index < SHARDS
    assert data['plan'] == dict(dataset=manifest['dataset'], revision=manifest['revision'],
                                methods=METHODS, ids=[i['id'] for i in items], shard=index, shards=SHARDS)
    batch = items[index * SIZE:(index + 1) * SIZE]
    totals = {m: Counter(dict.fromkeys(FIELDS, 0)) for m in METRICS}
    for item, row in zip(batch, data['results'], strict=True):
        gold = item['gold']
        assert row['id'] == item['id'] and row['repo'] == item['repo'] and row['gold'] == sorted(gold)
        assert 'error' not in row and set(row['methods']) == set(METHODS)
        assert all('error' not in r for r in row['methods'].values())
        candidate, baseline = [evaluate(row['methods'][m], gold) for m in METHODS]
        for name, counts in totals.items():
            if name == 'multi10' and len(gold) == 1:
                continue
            x, y = candidate[name], baseline[name]
            counts['candidate'] += x
            counts['baseline'] += y
            counts['wins' if x > y else 'losses' if x < y else 'ties'] += 1
    return totals


def run(index):
    assert sha256(MANIFEST.read_bytes()).hexdigest() == PIN and not os.getenv('REPOMAP_TUNE')
    with tempfile.TemporaryDirectory() as work:
        raw = Path(work) / 'private.json'
        ok = localize.run('pair/candidate', MANIFEST, work, raw, (index, SHARDS), False, [],
                          {'keywords', 'bm25', 'semble'}, 'pair/baseline', {})
        if not ok:
            raise ValueError('incomplete run')
        totals = aggregate(json.loads(MANIFEST.read_bytes()), json.loads(raw.read_bytes()), index)
    report = dict(shard=index, manifest=PIN, provenance=Path('pair/provenance.txt').read_text(), totals=totals)
    Path(f'counts-{index}.json').write_text(json.dumps(report, allow_nan=False))


def merge(folder):
    paths = sorted(folder.glob('*.json'))
    assert len(paths) == SHARDS
    totals = {m: Counter() for m in METRICS}
    provenance = set()
    seen = set()
    for path in paths:
        part = json.loads(path.read_bytes())
        i = part['shard']
        assert type(i) is int and i in range(SHARDS) and i not in seen and path.name == f'counts-{i}.json'
        seen.add(i)
        assert part['manifest'] == PIN and part['totals'].keys() == totals.keys()
        provenance.add(part['provenance'])
        for name, row in part['totals'].items():
            assert set(row) == set(FIELDS)
            n = sum(row[k] for k in ('wins', 'ties', 'losses'))
            assert (0 <= n <= SIZE if name == 'multi10' else n == SIZE)
            assert all(math.isfinite(x) and 0 <= x <= n for x in row.values())
            if name != 'ndcg':
                assert row['candidate'] - row['baseline'] == row['wins'] - row['losses']
            totals[name].update(row)
    assert len(provenance) == 1
    for name, row in totals.items():
        n = row['n'] = row['wins'] + row['ties'] + row['losses']
        assert n > 0
        if name == 'ndcg':
            for k in ('baseline', 'candidate'):
                row[k] /= n
    return dict(manifest=PIN, provenance=provenance.pop(), totals=totals)


if __name__ == '__main__':
    if not __debug__:
        raise SystemExit('validation requires assertions')
    if sys.argv[1] == 'run':
        run(int(sys.argv[2]))
    elif sys.argv[1:] == ['merge']:
        result = merge(Path('counts'))
        assert f"candidate {os.environ['GITHUB_SHA']}\n" in result['provenance']
        Path('verified-aggregate.json').write_text(json.dumps(result, indent=2, allow_nan=False))
        print('Exact paths, distinct file ranks; raw10 uses the first 10 spans. line/line5: overlap at 10/5; '
              'exact: exact hunk at 10. Counts except mean nDCG@10. multi10: multi-file only.\n')
        print('Metric | N | Baseline | Candidate | W / T / L\n---|---:|---:|---:|---:')
        for name, r in result['totals'].items():
            print(f"{name} | {r['n']} | {r['baseline']:.5g} | {r['candidate']:.5g} | "
                  f"{r['wins']} / {r['ties']} / {r['losses']}")
    else:
        raise SystemExit('invalid command')
