"""Open report and historical subject diagnostics. No label access until scoring."""
from collections import Counter,defaultdict
from functools import partial
import hashlib
import json
from pathlib import Path
import sys
from tempfile import TemporaryDirectory
from time import perf_counter
import traceback

import intent, subject_dev, training
from python_dev import panel
from run import capture, dev


def reports(root, *, ranges=False, include=None):
    tasks = dev.pins()
    for repo in dev.SCOPES:
        if include is not None and repo not in include: continue
        shard = [p for p in tasks if p['repo']==repo]
        with TemporaryDirectory(dir=root) as work:
            git = dev.fetch(repo,shard,work,depth=2200)
            for p in shard:
                files,gold,_ = dev.snapshot(git,p)
                query = dev.report(p,None)
                dev.require(not any(Path(f).name.lower() in query.lower() for f in gold),'filename')
                labels=dict.fromkeys(gold)
                if ranges:
                    before=dev.source_tree(git,p['parent'],dev.SCOPES[repo])
                    after=dev.source_tree(git,p['fix'],dev.SCOPES[repo])
                    labels={f:training.ranges(work,before[f],after[f]) for f in sorted(gold)}
                yield repo,p['parent'],files,[(query,labels)],work


def subjects(root):
    subject_dev.check_pins()
    h = hashlib.sha256()
    for repo,pin,ext in subject_dev.PINS:
        with TemporaryDirectory(dir=root) as work:
            training.git(work,'init','-q','--bare','--template=')
            training.git(work,'fetch','-q','--depth=800','--no-tags','--no-recurse-submodules',
                         '--no-auto-maintenance',f'https://github.com/{repo}.git',pin)
            suffixes = tuple('.'+s for s in ext.split(','))
            for base,files,cases in subject_dev.groups(work,pin,suffixes):
                h.update(json.dumps([repo,base,cases],sort_keys=True).encode())
                yield repo,base,files,cases,work
    dev.require(h.hexdigest()==subject_dev.EXPECTED_SHA256,'subject drift')


def tally(c, gold, base, past):
    if not gold:
        return
    c['queries'] += 1
    c['multi'] += len(gold)>1
    ok = gold.issubset(base[:10])
    new = intent.combine(base,past)
    for k,arm in [('control',base),('history',past),('combined',new)]:
        hit = gold.issubset(arm[:10])
        c[k+'_all10'] += hit
        c[k+'_multi10'] += hit and len(gold)>1
        c[k+'_top1'] += bool(arm) and arm[0] in gold
        c[k+'_wins'] += hit and not ok
        c[k+'_losses'] += ok and not hit
    c['rescue_pool5'] += not ok and len(gold)<=10 and gold.issubset(base[:10]+past[:5])
    c['expansion_pool10'] += not gold.issubset(base) and len(gold)<=10 and gold.issubset(base+past[:10])


def run(binary, stream, n):
    counts = defaultdict(lambda:defaultdict(Counter))
    clocks = Counter()
    for repo,base,files,cases,work in stream:
        rows = capture(binary,files,cases,paths_only=True)
        start = perf_counter()
        history = intent.build(intent.records(partial(training.git,work),base,files))
        clocks['build_ms'] += 1000*(perf_counter()-start)
        clocks['snapshots'] += 1
        clocks['docs'] += len(history[0])
        for (q,gold),row in zip(cases,rows):
            start = perf_counter()
            past = intent.predict(history,q)
            clocks['search_ms'] += 1000*(perf_counter()-start)
            for key,excluded in [('files',set()),('core',set(row['tests']))]:
                paths = [f['path'] for f in row[key]]
                tally(counts[key][repo], set(gold)-excluded, paths, [p for p in past if p not in excluded])
    result = dict(total_time=clocks)
    for key,groups in counts.items():
        c = Counter()
        for g in groups.values():
            c.update(g)
            c['project_win'] += g['combined_wins']>g['combined_losses']
            c['project_loss'] += g['combined_wins']<g['combined_losses']
        result[key] = dict(projects=len(groups),**c)
    dev.require(result['files']['queries']==n,'count drift')
    return result


def main():
    binary = Path(sys.argv[1]).resolve(strict=True)
    result = {}
    with TemporaryDirectory() as root:
        for title,fn,n in [('reports',reports,82),('python',panel.samples,182),('subjects',subjects,514)]:
            result[title] = run(binary,fn(Path(root)),n)
            print(title,n,flush=True)
    (Path(sys.argv[2])/'summary.json').write_text(json.dumps(result,indent=2,allow_nan=False)+'\n')


if __name__=='__main__':
    try:
        main()
    except Exception as e:
        frame=traceback.extract_tb(e.__traceback__)[-1]
        raise SystemExit(f'{type(e).__name__} at {Path(frame.filename).name}:{frame.lineno}') from None
