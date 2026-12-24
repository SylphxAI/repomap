"""Offline Study D protocol replay: python score.py path/to/results.jsonl.

Counts except mean NDCG; paired differences are candidate minus prior in
percentage points (100 x difference for NDCG). Only target trial one scores.
"""

import argparse
import json
import math
import random
from collections import defaultdict
from statistics import mean, median

ARMS = ('prior', 'candidate')
SEED = 20261223
DRAWS = 10_000


def projection(hits, gold):
    """Keep first distinct-file ranks and all raw top-ten gold occurrences."""
    indices = {path: i for i, path in enumerate(sorted(gold))}
    distinct = {}
    raw = []
    for pos, (path, start, end) in enumerate(hits[:100], 1):
        distinct.setdefault(path, len(distinct) + 1)
        if pos <= 10 and path in indices:
            raw.append([pos, indices[path], start, end])
    return {'ranks': [distinct.get(path) for path in indices], 'hits': raw}


def _metrics(record, ranges):
    ranks = [r for r in record['ranks'] if r is not None]
    last = max(ranks) if len(ranks) == len(ranges) else math.inf
    raw = set()
    labels = {(i,a,b) for i,spans in enumerate(ranges) for a,b in spans}
    overlap, exact = set(), set()
    for _, index, start, end in record['hits']:
        raw.add(index)
        if start is not None:
            for a, b in ranges[index]:
                if start <= b and a <= end:
                    overlap.add((index,a,b))
                if (start, end) == (a,b):
                    exact.add((index,a,b))
    ideal = sum(1 / math.log2(1 + r) for r in range(1, min(10, len(ranges)) + 1))
    dcg = sum(1 / math.log2(1 + r) for r in ranks if r <= 10)
    return dict(top1=int(1 in ranks), any10=int(any(r <= 10 for r in ranks)),
                all1=int(last <= 1), all5=int(last <= 5), all10=int(last <= 10),
                multi10=int(last <= 10) if len(ranges) > 1 else None,
                raw10=int(len(raw) == len(ranges)), line=int(bool(overlap)),
                exact=int(bool(exact)), ndcg=dcg / ideal,
                multi_exact=int(bool(exact)) if len(ranges)>1 else None,
                overlap_all=int(bool(labels) and overlap == labels),
                exact_all=int(bool(labels) and exact == labels),
                multi_exact_all=int(bool(labels) and exact == labels) if len(ranges)>1 else None)


def _observe(row, arm):
    data = row[arm]
    gold = row['gold']
    ranges = [gold[path] for path in sorted(gold)]
    if 'error' in data:
        return _metrics(projection([], gold), ranges), None
    trials = data['trials']
    times = data['trial_ms']
    rss = data['rss_samples_mib']
    if (len(trials) != 3 or any(len(t) > 100 for t in trials)
            or len(times) != 3 or len(rss) != 4
            or not all(math.isfinite(x) and x >= 0 for x in [data['first_ms'], *times, *rss])):
        raise ValueError(f"{row['id']} {arm}: invalid trials or timing samples")
    record = projection(trials[0], gold)
    for key in record:
        if key in data and data[key] != record[key]:
            raise ValueError(f"{row['id']} {arm}: inconsistent {key}")
    timing = dict(first_ms=data['first_ms'], warm_ms=median(times), rss_mib=median(rss))
    if arm == 'candidate':
        base = row['prior']
        if any(data[k] != base[k] for k in ('trial_ms','first_ms','rss_samples_mib')):
            raise ValueError('not the same search')
        for native, plan in zip(base['trials'], trials, strict=True):
            if ([x[0] for x in native] != [x[0] for x in plan] or native[10:] != plan[10:]
                or sum(b-a+1 for _,a,b in plan[:10]) > sum(b-a+1 for _,a,b in native[:10])):
                raise ValueError('inconsistent read budget')
        if len(data['client_ms'])!=3 or not all(math.isfinite(x) and x >= 0 for x in data['client_ms']):
            raise ValueError('invalid timing')
        timing['client_ms'] = median(data['client_ms'])
    return _metrics(record, ranges), timing


def _paired(rows, deltas):
    # As in bench/release-2.0/replay.py, insert strata in sorted repo order.
    # Each repo contributes exactly five tasks (three for Multi@10).
    clusters = defaultdict(list)
    for row, delta in zip(rows, deltas):
        if delta is not None:
            clusters[row['repo']].append(delta)
    cohorts = {row['repo']: row['cohort'] for row in rows}
    groups = defaultdict(list)
    for repo in sorted(clusters):
        groups[cohorts[repo]].append(sum(clusters[repo]))
    values = [d for d in deltas if d is not None]
    n = len(values)
    rng = random.Random(SEED)
    draws = sorted(100 * sum(sum(rng.choices(g, k=len(g))) for g in groups.values()) / n
                   for _ in range(DRAWS))
    return dict(n=n, wins=sum(d > 0 for d in values), ties=values.count(0),
                losses=sum(d < 0 for d in values), delta_pp=round(100 * mean(values), 2),
                ci95_pp=[round(draws[250], 2), round(draws[9749], 2)])


def _panel(rows):
    summary = dict(n=len(rows), multi_n=sum(len(r['gold']) > 1 for r in rows),
                   insertion_only_n=sum(not any(r['gold'].values()) for r in rows))
    scores = {}
    for arm in ARMS:
        metrics, timings = zip(*(_observe(r, arm) for r in rows))
        valid = [t for t in timings if t is not None]
        scores[arm] = metrics
        counts = {k: sum(m[k] for m in metrics if m[k] is not None)
                  for k in metrics[0] if k != 'ndcg'}
        counts['ndcg'] = round(mean(m['ndcg'] for m in metrics), 4)
        counts['errors'] = len(rows) - len(valid)
        timing = {k: median(t[k] for t in valid) if valid else None
                  for k in ('first_ms', 'warm_ms', 'rss_mib')}
        counts['lines'] = sum(b-a+1 for r in rows if 'trials' in r[arm]
                              for _,a,b in r[arm]['trials'][0][:10])
        if arm == 'candidate' and valid:
            times = sorted(t['client_ms'] for t in valid)
            timing.update(client_ms=median(times),client_p95_ms=times[math.ceil(0.95*len(times))-1])
        counts['timing'] = dict(n=len(valid), **timing)
        summary[arm] = counts
    summary['paired'] = {}
    for key in scores['prior'][0]:
        deltas = [c[key] - p[key] if p[key] is not None else None
                  for p, c in zip(scores['prior'], scores['candidate'])]
        summary['paired'][key] = _paired(rows, deltas)
    return summary


def score(rows):
    """Replay a complete panel; reject partial or unbalanced cluster samples."""
    rows = list(rows)
    if [r['id'] for r in rows] != [f'b{i:03}' for i in range(1, 241)]:
        raise ValueError('expected b001..b240 in order')
    repos = defaultdict(list)
    for row in rows:
        if not row['gold'] or row['cohort'] not in ('A', 'B', 'C'):
            raise ValueError(f"{row['id']}: missing gold files or invalid cohort")
        repos[row['repo']].append(row)
    cohorts = {c: [r for r in rows if r['cohort'] == c] for c in 'ABC'}
    if len(repos) != 48 or any(len(group) != 80 for group in cohorts.values()):
        raise ValueError('expected 48 repositories and 80 cases per cohort')
    for repo, group in repos.items():
        if (len(group) != 5 or len({r['cohort'] for r in group}) != 1
                or sum(len(r['gold']) > 1 for r in group) != 3):
            raise ValueError(f'{repo}: expected two single and three multi in one cohort')
    return dict(overall=_panel(rows), cohorts={c: _panel(g) for c, g in cohorts.items()},
                bootstrap=dict(seed=SEED, draws=DRAWS, unit='repo', strata='cohort'))


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('results')
    with open(parser.parse_args().results, encoding='utf-8') as receipt:
        print(json.dumps(score(json.loads(line) for line in receipt), indent=2, allow_nan=False))
