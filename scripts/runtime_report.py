"""Check release-sized runtime observations before reporting any comparisons."""
import json
import math
from pathlib import Path
from statistics import median
import sys

from bench_load import PINS


def samples(xs, n):
    if len(xs) != n or not all(math.isfinite(x) and x > 0 for x in xs):
        raise ValueError('incomplete or invalid observations')
    return xs


def report(root):
    snaps = [json.loads((root / f'snapshot{i}.json').read_text())['runs'] for i in ['',2,3,4]]
    for i, snap in enumerate(snaps):
        assert next(iter(snap)) == ('candidate-local' if i in (1,2) else 'baseline-local')
        assert snap['baseline-mounted']['answers'] == snap['candidate-mounted']['answers']
    load = json.loads((root / 'throughput.json').read_text())
    assert load['clients'] == 8 and load['rounds'] == 12 and set(load['repos']) == set(PINS)
    turns = load['rounds']
    versions = ('baseline', 'candidate')
    rows = {}
    for v in versions:
        trials = []
        for snap in snaps:
            trial = {}
            for kind in ('local', 'mounted'):
                arm = snap[f'{v}-{kind}']
                assert arm['sha256'] == load['binary'][v]
                cold = samples(arm['cold_ms'], 12)
                trial[f'{kind} first CLI ms'] = cold[0]
                trial[f'{kind} cached CLI median ms'] = median(cold[1:])
                trial[f'{kind} warm MCP median ms'] = median(samples(arm['warm_ms'], 60))
            mounted = snap[v + '-mounted']
            trial['fresh consumer median ms'] = median(samples(mounted['transfer_ms'], 3))
            trial['64 independent mounted agents, total USS MiB'] = sum(samples(mounted['uss_bytes'], 64)) / 2**20
            trials.append(trial)
        stats = rows[v] = {k: median(t[k] for t in trials) for k in trials[0]}
        scale = json.loads((root / f'scale-{v}.json').read_text())
        assert scale['complete'] and scale['binary'] == load['binary'][v]
        latencies = samples([x['ms'] for x in scale['rows']], 36)
        stats['500k mixed MCP median ms'] = median(latencies)
        stats['500k mixed MCP max ms'] = max(latencies)
    paired = {}
    for repo, result in load['repos'].items():
        arm = result['arms']['novel']
        assert result['pin'] == PINS[repo] and len(arm['tasks']) == 480 and len(arm['runs']) == 4 * turns
        assert not arm['changed_between_versions']
        for mode in ('shared', 'independent'):
            key = f'{repo} {mode} QPS'
            qps = {}
            for v in versions:
                group = [r for r in arm['runs'] if r['version'] == v and r['mode'] == mode]
                assert [r['turn'] for r in group] == list(range(turns))
                qps[v] = samples([r['qps'] for r in group], turns)
                rows[v][key] = median(qps[v])
                rows[v][f'{repo} {mode} p95 ms'] = median(samples([r['p95_ms'] for r in group], turns))
            paired[key] = median(b / a for a, b in zip(qps['baseline'], qps['candidate'])) - 1
    print('Four snapshot pairs (ABBA); median of trial summaries. 12 paired load rounds; 1 scale pair.\n')
    print('Metric | Baseline | Candidate | Median paired QPS change\n---|---:|---:|---:')
    for key, base in rows['baseline'].items():
        delta = f'{paired[key]:+.2%}' if key in paired else ''
        print(f"{key} | {base:.3f} | {rows['candidate'][key]:.3f} | {delta}")


if __name__ == '__main__':
    if not __debug__:
        raise SystemExit('validation requires assertions')
    report(Path(sys.argv[1]))
