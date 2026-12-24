"""Open-only screening. Project context once and score both highlight arms separately."""

from collections import Counter, defaultdict
import hashlib
import json
from pathlib import Path
import sys
from tempfile import TemporaryDirectory
from time import perf_counter
import traceback

import torch
from safetensors.torch import save_file

import constellation_pins
import mosaic
import mosaic_inputs
import paired
from intent_eval import reports, subjects
from python_dev import panel
import subject_dev
from run import capture, dev, reports as training_reports


def train(root):
    constellation_pins.test_pins()
    banned = set(panel.ROOTS) | set(dev.SCOPES) | {r for r, *_ in subject_dev.PINS}
    owners = {r.split('/')[0].casefold() for r in banned}
    stats = Counter()
    digest = hashlib.sha256()

    def example(group, repo, query, path, text, spans):
        dev.require(repo.split('/')[0].casefold() not in owners, 'training overlap')
        x = mosaic.pack(mosaic.encode(query, path, text))
        stats[group + '_files'] += 1
        stats[group + '_lines'] += len(x)
        stats[group + '_labels'] += len(spans)
        digest.update(json.dumps([group, repo, path, len(x), spans]).encode())
        digest.update(x.tobytes())
        return x

    def generate():
        seen = set()
        for repo, q, path, text, spans in mosaic_inputs.samples(root):
            if repo not in seen:
                seen.add(repo)
                print('project', len(seen), flush=True)
            yield example('history', repo, q, path, text, spans), spans, 1
        dev.require((len(seen), stats['history_files'], stats['history_lines'], stats['history_labels']) ==
                    (27, 91157, 41823513, 335195), 'training input drift')
        for repo, _, files, cases, _ in training_reports.samples(root):
            for q, gold in cases:
                stats['reports'] += 1
                for path, spans in sorted(gold.items()):
                    text = files[path]
                    if len(text) > 262144 or text.count(b'\n') + (not text.endswith(b'\n')) > 2048:
                        continue
                    yield example('report', repo, q, path, text, spans), spans, 12
        dev.require(stats['reports'] == 472, 'report input drift')

    t = perf_counter()
    torch.set_num_threads(3)
    net, trace = mosaic.fit(generate())
    return net, dict(stats, **trace, seconds=perf_counter() - t, input_sha256=digest.hexdigest())


def update(counts, raw, learned, lexical, gold):
    for plan in (learned, lexical):
        for context, mark in zip(raw, plan, strict=True):
            dev.require(mark['path'] == context['path'] and
                        context['start'] <= mark['start'] <= mark['end'] <= context['end'], 'escaped')
    paired.update(counts, raw, learned, gold)
    other = Counter()
    paired.update(other, lexical, learned, gold)
    for k, v in other.items():
        if k.startswith('raw_'):
            counts['lexical_' + k[4:]] += v
        if k.endswith(('_wins', '_losses')):
            counts['vs_lexical_' + k] += v
    labels = {(p, a, b) for p, ranges in gold.items() for a, b in ranges if a < b}
    counts['multiline_labels'] += len(labels)
    for name, spans in (('raw', raw), ('proposed', learned), ('lexical', lexical)):
        paths = {h['path'] for h in spans}
        counts[name + '_paths'] += len(paths)
        counts[name + '_complete_in_raw'] += gold.keys() <= paths
        counts[name + '_multiline_labels'] += len(labels & {(h['path'], h['start'], h['end']) for h in spans})


def evaluate(model, binary, stream, prior, n):
    counts = defaultdict(Counter)
    for repo, _, files, cases, _ in stream:
        rows = capture(binary, files, cases, paths_only=True)
        for (q, gold), row in zip(cases, rows, strict=True):
            raw = row['raw'][:10]
            start = perf_counter()
            learned, lexical = mosaic.predict(model, q, files, raw)
            c = counts[repo]
            c['both_highlights_ms'] += 1000 * (perf_counter() - start)
            update(c, raw, learned, lexical, gold)
    totals = Counter()
    for g in counts.values():
        totals.update(g)
        for key in ('exact', 'vs_lexical_exact', 'overlap', 'vs_lexical_overlap'):
            diff = g[key + '_wins'] - g[key + '_losses']
            totals[key + '_better_repos'] += diff > 0
            totals[key + '_worse_repos'] += diff < 0
    for k, v in prior.items():
        if k.startswith('raw_') or k in ('eligible', 'labels', 'multi', 'multiline_labels'):
            dev.require(totals[k] == v, 'control drift')
    dev.require(totals['eligible'] + totals['insertion_only'] == n, 'count drift')
    return totals


def main():
    binary = Path(sys.argv[1]).resolve(strict=True)
    out = Path(sys.argv[2])
    prior = json.loads(Path('results/51611059317/summary.json').read_text())
    result = {}
    with TemporaryDirectory() as scratch:
        root = Path(scratch)
        model, result['training'] = train(root)
        save_file(model.state_dict(), out / 'model.safetensors')
        torch.set_num_threads(1)
        for name, stream, n in [('report_dev', reports(root, ranges=True), 82),
                                ('python_dev', panel.samples(root), 182),
                                ('subject_dev', subjects(root), 514)]:
            result[name] = evaluate(model, binary, stream, prior[name], n)
            print(name, n, flush=True)
    (out / 'summary.json').write_text(json.dumps(result, indent=2, allow_nan=False) + '\n')


if __name__ == '__main__':
    try:
        main()
    except Exception as e:
        frame = traceback.extract_tb(e.__traceback__)[-1]
        raise SystemExit(f'{type(e).__name__} at {Path(frame.filename).name}:{frame.lineno}') from None
