"""Offline cross-check of frozen aggregate receipts. No benchmark inputs or inference."""

import hashlib
import json
from pathlib import Path
import re
from statistics import median
from subprocess import check_output

ROOT = Path(__file__).resolve().parents[1]
RUNTIME = '04afe46c38b5b3f32a7366ee702132f4fa179321'
RANK = '15de5b73eca12b05757b60b605e2d69c3ecec577'
PLAN = '97a4c62cbe4ad2565eb646bfb0a03093128f92a7'
SEAL = 'd1d399b5046721ddb966a6402cada3a5b9bb8434'
RETIRED = '69789dbd50cf043750bef8fe34276ea7bd76f641'
LOCK = '8062aee450e7ad63c26d99803146ad3005b07320'
MARKS = 'd9197f1a47f547384573548c1906aaee25132715'
ROUTE_PLAN = '8b84292b38e840261d48c29c623e4f8de40917c9'
ROUTE = '65dc9342a26e59c5d7dd5a1186e245c2b1b3a2d4'
ARMS = ('baseline', 'candidate')
INPUTS = {}


def require(ok, label):
    if not ok:
        raise ValueError(label)


def git(*args):
    return check_output(['git', '--no-replace-objects', *args], cwd=ROOT)


def read(commit, path):
    ref = f'{commit}:validation/{path}'
    data = git('cat-file', 'blob', ref)
    INPUTS[ref] = hashlib.sha256(data).hexdigest()
    return data


def frozen(history, names):
    for first, last in zip(history, history[1:]):
        git('merge-base', '--is-ancestor', first, last)
    for name in names:
        require(read(history[0], name) == read(history[-1], name), name)


def runtime():
    def raw(path):
        return read(RUNTIME, 'results/51536015015/' + path)

    hashes = json.loads(raw('original-sha256.json'))
    for name, digest in hashes.items():
        # Only the summary without per-request output was published for load.
        if name != 'throughput.json':
            require(hashlib.sha256(raw(name)).hexdigest() == digest, name)
    snapshots = [json.loads(raw(f'snapshot{i}.json'))['runs'] for i in ('', 2, 3, 4)]
    load = json.loads(raw('throughput-summary.json'))
    metrics = {}
    for arm in ARMS:
        require(load['binary'][arm].encode() in raw('provenance.txt'), arm)
        for mode in ('local', 'mounted'):
            runs = [s[arm + '-' + mode] for s in snapshots]
            for run in runs:
                require(run['answers'] == snapshots[0]['baseline-local']['answers'], 'different answers')
                require(run['sha256'] == load['binary'][arm], 'snapshot binary')
            for name, measure in [('first', lambda r: r['cold_ms'][0]),
                                  ('cached', lambda r: median(r['cold_ms'][1:])),
                                  ('warm', lambda r: median(r['warm_ms']))]:
                metrics.setdefault(mode + '_' + name + '_ms', []).append(median(map(measure, runs)))
            if mode == 'mounted':
                for r in runs:
                    require(len(r['uss_bytes']) == 64 and sum(r['uss_bytes']) == r['uss_total'], 'USS')
                metrics.setdefault('total_64_USS_MiB', []).append(median(r['uss_total'] for r in runs) / 2**20)
                metrics.setdefault('fresh_ms', []).append(median(median(r['transfer_ms']) for r in runs))
        scale = json.loads(raw(f'scale-{arm}.json'))
        require(scale['binary'] == load['binary'][arm] and scale['complete'], 'scale')
        require(scale['index']['code_files'] == 500000 and len(scale['rows']) == 36, 'scale size')
        for fn in (median, max):
            metrics.setdefault('mixed_' + fn.__name__ + '_ms', []).append(fn(r['ms'] for r in scale['rows']))
    qps = {}
    for project, repo in load['repos'].items():
        for mode in ('independent', 'shared'):
            key = project + '_' + mode
            runs = [r for r in repo['arms']['novel']['runs'] if r['mode'] == mode]
            by = {(r['turn'], r['version']): r for r in runs}
            require(len(runs) == len(by) == 24, key)
            metrics[key + '_p95_ms'] = [median(by[i, arm]['p95_ms'] for i in range(12)) for arm in ARMS]
            qps[key] = median(100 * (by[i, 'candidate']['qps'] / by[i, 'baseline']['qps'] - 1) for i in range(12))
    times = re.findall(r'2001 files, 121 lines, 1000 alternating replacements including parse; editor setup '
                       r'[\d.]+µs; p50 ([\d.]+)µs, p95 ([\d.]+)µs, max ([\d.]+)µs', raw('edit.log').decode())
    require(len(times) == 1, 'held latency')
    edit = [float(t) for t in times[0]]
    require(len(metrics) == 14 and len(qps) == 4, 'runtime scope')
    return {'lower_better_2.0_vs_candidate': {k: list(map(lambda x: round(x, 3), pair)) for k, pair in metrics.items()},
            'median_paired_QPS_gain_pct': {k: round(v, 2) for k, v in qps.items()},
            'nonregressing_summaries': sum(b <= a for a, b in metrics.values()) + sum(x >= 0 for x in qps.values()),
            'held_121_lines_us_p50_p95_max': edit,
            'held_p95_below_1ms': edit[1] < 1000, 'mounted_first_median_below_20ms': metrics['mounted_first_ms'][1] < 20}


def paired(row, n, base, test):
    w, t, l = (row[k] for k in ('wins', 'ties', 'losses'))
    require(w + t + l == row['n'] == n and min(w, t, l) >= 0, 'W/T/L')
    require(test - base == w - l and 0 <= base - l <= t, 'margins')


def localization():
    frozen([PLAN, SEAL, RETIRED, LOCK, MARKS], ['marks/' + f for f in (
        'PROTOCOL.md', 'analyze.py', 'custody.py', 'measure.py')])
    frozen([SEAL, MARKS], ['marks/SEAL.json'])
    frozen([LOCK, MARKS], ['replication/' + f for f in ('highlight.py', 'check.py')])
    seal = json.loads(read(SEAL, 'marks/SEAL.json'))
    retirement = read(RETIRED, 'marks/RETIRED.md').decode()
    require(seal['manifest_sha256'] + '  manifest.json' in retirement, 'seal')
    require((seal['owners'], seal['projects'], seal['primary_languages'], seal['subjects']) == (96, 96, 16, 480), 'panel')
    raw = read(MARKS, 'marks/aggregate.json')
    require(hashlib.sha256(raw).hexdigest() + '  aggregate.json' in retirement, 'retirement')
    study = json.loads(raw)
    blind = study['overall']
    require((blind['n'], blind['multi'], blind['search_errors'], blind['plan_errors']) == (480, 288, 0, 0), 'blind')
    rank = json.loads(read(RANK, 'results/verified-aggregate.json'))
    replica = json.loads(read(MARKS, 'replication/results/51633726164/aggregate.json'))
    require(rank['manifest'] == replica['manifest'], 'Verified manifest')
    model = 'train/results/51621540196/model.safetensors'
    frozen([PLAN, MARKS], [model])
    digest = INPUTS[f'{PLAN}:validation/{model}']
    require(digest in replica['provenance'] and digest.encode() in read(LOCK, 'replication/MARKS.md'), 'model')
    files = {}
    for key, n in [('all10', 500), ('multi10', 71)]:
        row = rank['totals'][key]
        paired(row, n, row['baseline'], row['candidate'])
        files[key] = [row['baseline'], row['candidate'], n]
        same = replica['totals']['native']['multi_all10' if key == 'multi10' else key]
        require(row['baseline'] == same['baseline'] == same['caller'], 'unchanged rank')
    files['net_shortfall_to_93_and_95'] = [goal - files['all10'][1] for goal in (465, 475)]
    out = {'Verified_separate_ranker': files, 'D+': {}, 'Verified': {}}
    arms = ('native', 'lexical', 'mosaic')
    gates = {p: True for p in ('D+', 'Verified')}
    for key in ('exact', 'multi_exact', 'exact_all', 'multi_exact_all', 'line', 'overlap_all'):
        multi = key.startswith('multi_')
        counts = [blind[a][key] for a in arms]
        for a, value in zip(arms, counts):
            require(sum(r[a][key] for r in study['cohorts'].values()) == value, 'D+ cohorts')
        out['D+'][key] = counts + [288 if multi else 480]
        rep = [replica['totals'][a][key] for a in arms[:2]]
        out['Verified'][key] = [r['baseline'] for r in rep] + [rep[0]['caller'], 71 if multi else 500]
        for i, control in enumerate(arms[:2]):
            r = blind['vs_' + control][key]
            paired(r, out['D+'][key][-1], counts[i], counts[-1])
            paired(rep[i], out['Verified'][key][-1], rep[i]['baseline'], rep[0]['caller'])
            require(rep[0]['caller'] == rep[i]['caller'], 'replication margins')
            if key in ('exact', 'multi_exact'):
                gates['D+'] &= counts[i] < counts[-1] if multi else r['ci95_pp'][0] > 0
                gates['Verified'] &= rep[i]['baseline'] < rep[i]['caller']
    require(gates['D+'] == blind['advance'], 'D+ gate')
    out['passed_both_controls'] = gates
    out['both_mark_clients_extra_median_ms'] = {'D+': round(study['timing']['client_ms']['median'], 2),
                                                'Verified': round(replica['plan_ms']['p50'], 2)}
    return out


def route():
    frozen([ROUTE_PLAN, ROUTE], ['agent/route/' + f for f in ('README.md', 'route.py', 'sample.py', 'score.py')])
    results = json.loads(read(ROUTE, 'agent/route/receipts/results.json'))
    meta = json.loads(read(ROUTE, 'agent/route/receipts/meta.json'))
    primary = ('trace', 'rg', 'prune')
    arms = (*primary, 'impact', 'matched', 'sites')
    groups = {'high': 88, 'moderate': 26, 'simple': 24}
    out = {}
    require(meta['n'] == sum(groups.values()) and results['high']['packages'] == 23, 'agent sample')
    for group, n in (*groups.items(), ('pooled', meta['n'])):
        row = results[group]
        require(n == row['n'], group)
        sites = row['sites']
        out[group] = {}
        for name in arms:
            arm = row[name]
            require(n == arm['calls'] and arm['tokens'] == arm['prompt'] + arm['output'], 'usage')
            require(0 <= arm['solve'] <= min(arm['exact_edits'], arm['tag'], n), 'solves')
            if group == 'pooled':
                for key in ('solve', 'prompt', 'output', 'calls'):
                    require(sum(results[g][name][key] for g in groups) == arm[key], key)
            if name == 'sites':
                continue
            comparison = row['vs_' + name]
            w, t, l = comparison['wtl']
            paired(dict(n=n, wins=w, ties=t, losses=l), n, arm['solve'], sites['solve'])
            delta = round(100 * (sites['solve'] - arm['solve']) / n, 2)
            saved = round(100 * (1 - sites['tokens'] / arm['tokens']), 2)
            require(delta == comparison['delta_pp'][0] and saved == comparison['saved_pct'][0], 'agent effect')
            out[group][name] = [arm['solve'], arm['tokens'], delta, saved]
        out[group]['sites'] = [sites['solve'], sites['tokens']]
    high = results['high']
    out['passed_high_ambiguity_vs_trace_rg_prune'] = all(
        high['sites']['solve'] > high[a]['solve'] and 10 * high['sites']['tokens'] <= 7 * high[a]['tokens']
        for a in primary)
    out['total_model_calls'] = sum(results['pooled'][arm]['calls'] for arm in arms)
    return out


if __name__ == '__main__':
    summary = {'runtime': runtime(), 'localization': localization(), 'agent_synthetic_go': route()}
    print(json.dumps({**summary, 'input_sha256': INPUTS}, sort_keys=True, indent=2))
