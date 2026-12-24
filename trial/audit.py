"""Post-lock cross-check. No engine calls. Python 3.12 without -O."""

import json
import sys
from collections import Counter
from hashlib import sha256
from pathlib import Path

BASE = Path(__file__).resolve().parent
ENGINES = ['candidate', 'v2', 'aider', 'rg', 'scip']


def load(path):
    return json.loads(path.read_bytes())


def latency(ns):
    ns.sort()
    return {f'p{p}_ms': ns[(len(ns) * p - 1) // 100] / 1e6 if ns else None for p in (50, 99)}


def check(receipt):
    if not __debug__:
        raise SystemExit('Run without -O')
    for line in (receipt / 'binaries-and-source.sha256').read_text().splitlines():
        expected, name = line.split('  ')
        if name.startswith(('trial/', '.github/')):
            assert sha256((BASE.parent / name).read_bytes()).hexdigest() == expected, name
    for line in (receipt / 'SHA256SUMS').read_text().splitlines():
        expected, name = line.split('  ')
        assert sha256((receipt / name).read_bytes()).hexdigest() == expected, name
    raw = receipt / 'locked'
    stamp = load(raw / 'lock.json')
    seal = load(BASE / 'seal.json')
    assert sha256((BASE / 'panel.enc').read_bytes()).hexdigest() == seal['escrow']
    assert sha256((raw / 'manifest.json').read_bytes()).hexdigest() == seal['manifest']
    assert sha256((raw / 'results.jsonl').read_bytes()).hexdigest() == stamp['sha256']
    data = load(raw / 'manifest.json')
    inputs = load(raw / 'inputs.json')
    report = load(receipt / 'summary.json')
    sessions = [json.loads(line) for line in (raw / 'results.jsonl').read_bytes().splitlines()]
    assert len(sessions) == 185
    assert len({(s['session'], s['engine']) for s in sessions}) == 185
    assert all(s['samples'] > 0 and s['peak'] > 0 for s in sessions)
    assert all(a['end'] <= b['start'] for a, b in zip(sessions[:-1], sessions[1:], strict=True))
    assert all(s['start'] < s['end'] <= stamp['locked'] for s in sessions)
    loc, edits = data['localization'], data['scale']['edits']
    projects = data['projects']
    assert len({p['repo'].split('/')[0].casefold() for p in projects}) == len(projects) == 24
    assert all(p['created'] >= '2026-12-23' for p in projects)
    assert len(set(data['refs'])) == 55
    for q in loc:
        assert q['files'] >= 100 and 1 <= len(q['gold']) <= 5
        assert len({projects[i]['language'] for i in q['projects']}) == len(q['projects']) == 3
    for i, session in enumerate([q['id'] for q in loc] + ['scale']):
        batch = sessions[i * 5 : i * 5 + 5]
        assert all(s['session'] == session for s in batch)
        assert [s['engine'] for s in batch] == [ENGINES[(i + j) % 5] for j in range(5)]
    tasks = {q['id']: q for q in loc + edits}
    assert len(tasks) == len(inputs) == 136 and len(loc) == 36
    assert len({q['query'] for q in tasks.values()}) == 136
    assert set(inputs) == set(tasks)
    assert {q['id'] for q in loc} | {'scale'} == {s['session'] for s in sessions}
    assert set(ENGINES) == {s['engine'] for s in sessions}
    for workload, requests in [('edits', edits), ('localization', loc)]:
        scale = workload == 'edits'
        scores = report[workload]
        assert [sum(inputs[q['id']][i] for q in requests) for i in [0, 1]] == [
            scores['input_tokens'][k] for k in ['query', 'buffer']
        ]
        for engine in ENGINES:
            observations = [
                s for s in sessions if s['engine'] == engine and (s['session'] == 'scale') == scale
            ]
            assert len(observations) == (1 if scale else len(loc))
            good, partial, fresh = set(), set(), set()
            returned = {}
            errors = Counter()
            for s in observations:
                group = edits if scale else [tasks[s['session']]]
                assert s['projection'] == (data['scale'] if scale else group[0])['projection']
                assert len(s['rows']) <= len(group)
                for i, q in enumerate(group):
                    key = q['id']
                    if i >= len(s['rows']):
                        errors[s['failure']] += 1
                        continue
                    r = s['rows'][i]
                    assert r['id'] == key
                    if 'error' in r:
                        errors[r['error']] += 1
                        continue
                    assert key not in returned
                    returned[key] = r
                    first = []
                    for p in r['paths']:
                        if p not in first:
                            first.append(p)
                        if len(first) == 10:
                            break
                    hits = sum(p in first for p in q['gold'])
                    if hits:
                        partial.add(key)
                    if hits == len(q['gold']):
                        good.add(key)
                        if r['contains']:
                            fresh.add(key)
            if engine == 'candidate':
                reference = good
            total = sum(r['tokens'] for r in returned.values())
            win, loss = len(reference - good), len(good - reference)
            metrics = dict(
                n=len(requests),
                all10=len(good),
                any10=len(partial),
                returned=len(returned),
                failures=dict(errors),
                candidate_wtl=[win, len(requests) - win - loss, loss],
                warm_failures=sum('ns' not in s.get('warm', {}) for s in observations),
                peak_rss_bytes=max(s['peak'] for s in observations),
                output_tokens=total,
                output_bytes=sum(r['bytes'] for r in returned.values()),
                tokens_per_return=total / len(returned) if returned else None,
                tokens_per_all=total / len(good) if good else None,
                init=latency([s['init_ns'] for s in observations if 'init_ns' in s]),
                warm=latency([s['warm']['ns'] for s in observations if 'ns' in s.get('warm', {})]),
                responses=latency([r['ns'] for r in returned.values()]),
                hits=latency([returned[k]['ns'] for k in good]),
            )
            if scale:
                metrics.update(
                    contains=sum(r['contains'] for r in returned.values()),
                    path_and_contains=len(fresh),
                    exact_hits=latency([returned[k]['ns'] for k in fresh]),
                )
            else:
                groups = {'multi': [], 'components': []}
                for q in loc:
                    groups.setdefault(q['language'], []).append(q['id'])
                    if q['components']:
                        groups['components'].append(q['id'])
                    if len(q['gold']) > 1:
                        groups['multi'].append(q['id'])
                metrics['groups'] = {
                    name: {'n': len(ids), 'all10': len(good.intersection(ids))}
                    for name, ids in groups.items()
                }
            assert metrics == scores[engine], (workload, engine)
    print('All hosted reductions agree:', stamp)
    return data, inputs


if __name__ == '__main__':
    panel, costs = check(Path(sys.argv[1]))
    if '--inputs' in sys.argv:
        import tiktoken
        from panel import digest, encoded
        from workload import scale

        fs, edits = scale(panel['seed'])
        assert len(fs) == 500 and sum(b.count(b'\n') for b in fs.values()) == 500000
        assert len({e['buffer']['path'] for e in edits}) == 1
        expected = panel['scale']
        assert digest(fs) == expected['projection']
        assert sha256(encoded(edits)).hexdigest() == expected['requests']
        for q, record in zip(edits, expected['edits'], strict=True):
            assert (q['id'], q['query']) == (record['id'], record['query'])
            assert [q['buffer']['path']] == record['gold']
            assert sha256(q['buffer']['source'].encode()).hexdigest() == record['source']
        enc = tiktoken.get_encoding('cl100k_base')
        for q in panel['localization'] + edits:
            buf = q.get('buffer', {}).get('source', '')
            assert costs[q['id']] == [len(enc.encode(s, disallowed_special=())) for s in (q['query'], buf)]
        import re

        symbols = re.compile(rb'v[0-9a-f]{18}')
        old = set(symbols.findall(b'\n'.join(fs.values())))
        queries = {e['query'].encode() for e in edits}
        assert len(old) == 50000 and not old.intersection(queries)
        for e in edits:
            assert queries.intersection(symbols.findall(e['buffer']['source'].encode())) == {
                e['query'].encode()
            }
        print('Input costs, scale and fresh identifiers verified.')
    if '--sources' in sys.argv:
        import tempfile

        from panel import EXT, eligible, git, reconstruct, repo, sources
        from workload import schedule

        with tempfile.TemporaryDirectory() as work:
            files = reconstruct(panel, Path(work))
            assert all(panel[k] == v for k, v in schedule(panel, files).items())
            for p, projections in zip(panel['projects'], files, strict=True):
                db, _ = repo(Path(work), p['repo'], p['tip'])
                for c, before in zip(p['cases'], projections, strict=True):
                    assert git(db, 'show', '-s', '--format=%P', c['commit']).decode().strip() == c['parent']
                    assert git(db, 'show', '-s', '--format=%s', c['commit']).decode().strip() == c['query']
                    diff = git(
                        db,
                        'diff',
                        '--no-ext-diff',
                        '--no-renames',
                        '--name-only',
                        '-z',
                        c['parent'],
                        c['commit'],
                    )
                    assert (
                        sorted(p for p in diff.decode(errors='surrogateescape').split('\0') if eligible(p))
                        == c['gold']
                    )
                    after = sources(db, c['commit'])
                    assert all(before[path] != after[path] for path in c['gold'])
                    assert p['language'] in {EXT[Path(path).suffix] for path in c['gold']}
                    assert not any(Path(path).name.lower() in c['query'].lower() for path in before)
        print('Reconstructed public Git projections, labels and workload agree with precommit.')
    if '--overlap' in sys.argv:
        from panel import git

        pins = panel['refs'] + ['79e3d485d01267da928432cb82a46fb0fc748350']
        blobs = set()
        for ref in pins:
            entries = git(BASE.parent, 'ls-tree', '-r', ref).splitlines()
            blobs.update(row.split()[2] for row in entries if b' blob ' in row)
        content = git(BASE, 'cat-file', '--batch', data=b'\n'.join(sorted(blobs)) + b'\n').lower()
        assert not any(p['repo'].lower().encode() in content for p in panel['projects'])
        assert not any(q['query'].lower().encode() in content for q in panel['localization'])
        print('No full repo/subject matches in the prior tips or freeze:', len(blobs), 'distinct blobs.')
