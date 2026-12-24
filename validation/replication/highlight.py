"""Locked replication of fixed-context marks, aggregate only."""
from check import (BASE, PIN, PRODUCT, SIZE, SHARDS, FIELDS, Counter, Path,
                   sys, os, json, math, median, tempfile, time, sha256,
                   localize, pair, counters, lines, get_hits, sign_test)


def predictor():
    # check has already bound the 2.0 scorer. The sealed harness also needs
    # its own separate reads/replay.py for the Git pin rehydrator import.
    sys.modules.pop('replay', None)
    sys.path.insert(0, str(BASE / 'validation/marks'))
    import measure
    return measure.revise, measure.load()


def empty():
    return {k:counters() for k in ('native','lexical')}


def record(totals, gold, raw, plans):
    assert set(plans) == {'lexical', 'mosaic'}
    for key, marks in plans.items():
        for (p,a,b),(q,s,t) in zip(raw[:10], marks, strict=True):
            assert p == q and a <= s <= t <= b
            assert t-s < (1 if key == 'lexical' else 16)
    # check.pair asserts total line budget; a learned highlight can be
    # wider than a one-line mark. Compare each to context, then compare
    # scores of highlights directly under the slot constraint above.
    for arm, base in [('native',raw), ('lexical',plans['lexical']+raw[10:])]:
        other = plans['mosaic']+raw[10:]
        if arm == 'native':
            pair(totals[arm], gold, base, other)
        else:
            from check import assess, METRICS
            a, b = assess(gold,base), assess(gold,other)
            for k in METRICS:
                x, y = a[k], b[k]
                for prefix in (('', 'multi_') if len(gold)>1 else ('',)):
                    counter = totals[arm][prefix+k]
                    counter['baseline'] += x
                    counter['caller'] += y
                    counter['wins' if y>x else 'losses' if y<x else 'ties'] += 1
    return dict(native=lines(raw), **{k:lines(plan) for k,plan in plans.items()})


def run(i):
    revise, model = predictor()
    assert 0 <= i < SHARDS and not os.getenv('REPOMAP_TUNE')
    seal = json.loads((BASE / 'validation/marks/SEAL.json').read_bytes())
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
    totals, times = empty(), []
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
            costs.update(record(totals, item["gold"], raw, plan))
    part = dict(shard=i, manifest=PIN, provenance=Path('bin/provenance').read_text(),
                totals=totals, costs=costs, sorted_ms=sorted(times))
    Path(f'counts-{i}.json').write_text(json.dumps(part, allow_nan=False))


def merge(folder, sha):
    totals, times, sources = empty(), [], set()
    costs = Counter()
    assert len(list(folder.glob('*.json'))) == SHARDS
    for i in range(SHARDS):
        part = json.loads((folder / f'counts-{i}.json').read_bytes())
        assert part['shard'] == i and part['manifest'] == PIN
        sources.add(part['provenance'])
        assert part['totals'].keys() == totals.keys()
        for arm, data in part['totals'].items():
            assert data.keys() == totals[arm].keys()
            for name, row in data.items():
                assert set(row) == set(FIELDS)
                n = sum(row[k] for k in ('wins','ties','losses'))
                assert (0 <= n <= SIZE if name.startswith('multi_') else n == SIZE)
                assert all(type(v) is int and 0 <= v <= n for v in row.values())
                assert row['caller'] - row['baseline'] == row['wins'] - row['losses']
                assert row['caller'] == part['totals']['native'][name]['caller']
                totals[arm][name].update(row)
        assert len(part['sorted_ms']) == SIZE and all(math.isfinite(x) and x >= 0 for x in part['sorted_ms'])
        times.extend(part['sorted_ms'])
        assert 0 <= part['costs']['lexical'] <= part['costs']['mosaic'] <= part['costs']['native']
        costs.update(part['costs'])
    assert len(sources) == 1
    source = sources.pop()
    assert source.startswith(sha + '\n' + PRODUCT + '\n')
    p = {}
    for arm, data in totals.items():
        for name, row in data.items():
            row['n'] = row['wins'] + row['ties'] + row['losses']
            assert row['n'] == (71 if name.startswith('multi_') else 500)
            if name.endswith('all10'):
                assert row['ties'] == row['n']
        primary = data['exact']
        p[arm] = sign_test(primary['wins'], primary['losses'])
    return dict(manifest=PIN, provenance=source, totals=totals, lines=costs,
                exact_sign_two_sided=p,
                plan_ms=dict(p50=median(times), p95=sorted(times)[math.ceil(.95*len(times))-1]))


def smoke():
    revise, model = predictor()
    with tempfile.TemporaryDirectory() as work:
        root = Path(work)
        (root/'file.py').write_bytes(b'def work():\n    return 17\n')
        hits = [dict(file='file.py', start=1, end=2)]*13
        output = revise(root, {'file.py':'file.py'}, 'Check work output', hits, model)
        record(empty(), {'file.py':[[1,1]]}, [['file.py',1,2]]*13, output)


if __name__ == '__main__':
    if not __debug__:
        raise SystemExit(1)
    if sys.argv[1:] == ['merge']:
        result = json.dumps(merge(Path('counts'), os.environ['GITHUB_SHA']), indent=2, allow_nan=False)
        Path('aggregate.json').write_text(result+'\n')
        print('```json\n'+result+'\n```')
    elif sys.argv[1:] == ['smoke']:
        smoke()
    elif sys.argv[1] == 'run':
        run(int(sys.argv[2]))
    else:
        raise SystemExit(1)
