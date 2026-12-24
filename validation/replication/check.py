"""One fixed, aggregate-only replication. No output of issues or gold rows."""
from collections import Counter
from hashlib import sha256
import json
import math
import os
from pathlib import Path
from statistics import median
import sys
import tempfile
import time

BASE = Path(__file__).resolve().parents[2]
sys.path[:0] = [str(BASE / name) for name in ('bench/release-2.0', 'bench/localization', 'validation/reads')]
import localize
from replay import score as release_score
from score import projection, _metrics

PRODUCT = 'bf30095195bae336dd903906f4d25e7a92a44010'
PIN = '921eccc57720b23d7b012c609a9067ddd73956c95b2a104c909a89fe7309b445'
SHARDS, SIZE = 25, 20
METRICS = ('all10', 'exact', 'line', 'exact_all', 'overlap_all')
FIELDS = ('baseline', 'caller', 'wins', 'ties', 'losses')


def counters():
    return {prefix + k: Counter(dict.fromkeys(FIELDS, 0))
            for k in METRICS for prefix in ('', 'multi_')}


def assess(gold, spans):
    assert len(spans) <= 100
    for p, a, b in spans:
        assert p and type(a) is type(b) is int and 1 <= a <= b
    by_path = [gold[p] for p in sorted(gold)]
    record = projection(spans, gold)
    results = _metrics(record, by_path)
    assert all(results[k] == v for k, v in release_score(record, by_path).items())
    return results


def lines(spans):
    return sum(b-a+1 for _, a, b in spans[:10])


def pair(totals, gold, raw, plan):
    assert [s[0] for s in raw] == [s[0] for s in plan]
    assert plan[10:] == raw[10:] and lines(plan) <= lines(raw)
    a, b = assess(gold, raw), assess(gold, plan)
    for key in METRICS:
        x, y = a[key], b[key]
        for prefix in (('', 'multi_') if len(gold) > 1 else ('',)):
            counts = totals[prefix + key]
            counts['baseline'] += x
            counts['caller'] += y
            counts['wins' if y > x else 'losses' if y < x else 'ties'] += 1


def get_hits(binary, root, query):
    with localize.repomap_index(binary, root, True) as (env, _):
        mcp = localize.Mcp(binary, root, env)
        try:
            args = dict(query=query, limit=100, include_content=False, format='json')
            res = mcp.call('tools/call', dict(name='search', arguments=args))['result']
            assert not res.get('isError')
            return json.loads(res['content'][0]['text'])['hits']
        finally:
            mcp.close()


def run(i):
    from compare import revise, weights
    model = weights()
    assert 0 <= i < SHARDS and not os.getenv('REPOMAP_TUNE')
    seal = json.loads((BASE / 'validation/reads/SEAL.json').read_bytes())
    folder = Path.home() / '.cache/sylphx/models/potion-code-16M-v2'
    for f, name in [('model.q8', 'model_q8_sha256'), ('vocab.txt', 'vocab_sha256')]:
        assert sha256((folder / f).read_bytes()).hexdigest() == seal[name]
    data = (BASE / 'bench/localization/manifest.json').read_bytes()
    assert sha256(data).hexdigest() == PIN
    manifest = json.loads(data)
    tasks = localize.selection(manifest)
    assert len(tasks) == manifest['instances'] == SHARDS * SIZE
    ds = {r['instance_id']: r['problem_statement'] for r in localize.load_dataset(
        manifest['dataset'], manifest['revision'])}
    totals, times = counters(), []
    costs = Counter()
    with tempfile.TemporaryDirectory() as work:
        for item in tasks[i*SIZE:(i+1)*SIZE]:
            root = Path(localize.checkout(work, item['repo'], item['base_commit']))
            q = ds[item['id']][:localize.MAX_QUERY_CHARS]
            hits = get_hits('bin/repomap', str(root), q)
            ids = {h['file']: h['file'] for h in hits}
            raw = [[h['file'], h['start'], h['end']] for h in hits]
            for p, _, _ in raw[:10]:
                f = root / p
                assert f.is_file() and f.resolve() == f and f.is_relative_to(root)
            t = time.perf_counter_ns()
            plan = revise(root, ids, q, hits, model)
            times.append((time.perf_counter_ns()-t)/1e6)
            pair(totals, item['gold'], raw, plan)
            costs.update(baseline=lines(raw), caller=lines(plan))
    part = dict(shard=i, manifest=PIN, provenance=Path('bin/provenance').read_text(),
                totals=totals, costs=costs, sorted_ms=sorted(times))
    Path(f'counts-{i}.json').write_text(json.dumps(part, allow_nan=False))


def sign_test(w, l):
    n = w+l
    return min(1., 2 * sum(math.comb(n, k) for k in range(min(w,l)+1)) / 2**n)


def merge(folder, sha):
    totals, times, sources = counters(), [], set()
    costs = Counter()
    assert len(list(folder.glob('*.json'))) == SHARDS
    for i in range(SHARDS):
        part = json.loads((folder / f'counts-{i}.json').read_bytes())
        assert part['shard'] == i and part['manifest'] == PIN
        sources.add(part['provenance'])
        assert part['totals'].keys() == totals.keys()
        for name, row in part['totals'].items():
            assert set(row) == set(FIELDS)
            n = sum(row[k] for k in ('wins','ties','losses'))
            assert (0 <= n <= SIZE if name.startswith('multi_') else n == SIZE)
            assert all(type(v) is int and 0 <= v <= n for v in row.values())
            assert row['caller'] - row['baseline'] == row['wins'] - row['losses']
            totals[name].update(row)
        assert len(part['sorted_ms']) == SIZE and all(math.isfinite(x) and x >= 0 for x in part['sorted_ms'])
        times.extend(part['sorted_ms'])
        assert 0 <= part['costs']['caller'] <= part['costs']['baseline']
        costs.update(part['costs'])
    assert len(sources) == 1
    source = sources.pop()
    assert source.startswith(sha + '\n' + PRODUCT + '\n')
    for name, row in totals.items():
        row['n'] = row['wins'] + row['ties'] + row['losses']
        assert row['n'] == (71 if name.startswith('multi_') else 500)
        if name.endswith('all10'):
            assert row['ties'] == row['n']
    primary = totals['exact']
    return dict(manifest=PIN, provenance=source, totals=totals, lines=costs,
                exact_sign_two_sided=sign_test(primary['wins'], primary['losses']),
                plan_ms=dict(p50=median(times), p95=sorted(times)[math.ceil(.95*len(times))-1]))


if __name__ == '__main__':
    if not __debug__:
        raise SystemExit(1)
    if sys.argv[1:] == ['merge']:
        result = json.dumps(merge(Path('counts'), os.environ['GITHUB_SHA']), indent=2, allow_nan=False)
        Path('aggregate.json').write_text(result+'\n')
        print('```json\n'+result+'\n```')
    elif sys.argv[1] == 'run':
        run(int(sys.argv[2]))
    else:
        raise SystemExit(1)
