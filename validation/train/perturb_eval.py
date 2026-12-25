"""One fixed, report-trained model on development panels. No label inputs."""
from collections import Counter, defaultdict
from hashlib import sha256
import json
from pathlib import Path
import sys
from tempfile import TemporaryDirectory
from time import perf_counter
import traceback

import numpy as np
import torch

from intent_eval import reports, subjects, panel
from lattice_data import Index, align, history
from perturb_fit import Model, lf
from perturb_data import readings, design, VIEWS, WIDTH
from run import capture


def load():
    p = Path('perturb/full.npz')
    if sha256(p.read_bytes()).hexdigest()!='cbff38fb0db61b2c93d53cffbe1190b0a82c7ec3d498fb564630edb32486066a':
        raise ValueError('fit drift')
    model = Model(False)
    with np.load(p,allow_pickle=False) as data:
        model.load_state_dict({k:torch.from_numpy(a) for k,a in data.items()},strict=True)
    return model.eval()


def collect(binary,files,queries):
    keys = list(dict.fromkeys(s for q in queries for s in [q]+readings(q) if s))
    rows = capture(binary,files,[(s,{}) for s in keys],paths_only=True)
    lookup = dict(zip(keys,rows,strict=True))
    orders = {s:[f['path'] for f in row['files']] for s,row in lookup.items()}
    for q in queries:
        yield orders[q],lookup[q],[orders[s] if s else None for s in readings(q)]


@torch.inference_mode()
def infer(model,idx,source,query,paths,row,probes):
    n = len(paths)
    if not n:
        return []
    x,m,z,v,_ = lf.allocate(1)
    p = np.zeros((1,lf.SLOTS,VIEWS,WIDTH),np.float32)
    x[0,:n],m[0,:n,:min(lf.LEADS,n)],z[0,:n] = align(idx,source,query,row['files'],row['pairs'][0])
    v[0,:n] = True
    p[0,:n] = design(paths,probes)
    scores = model(*(torch.from_numpy(a) for a in (x,m,z,v,p)))
    order = lf.order(scores,torch.from_numpy(v))[0,:n]
    return [paths[i] for i in order.tolist()]


def score(counts,labels,paths,ten):
    gold = set(labels)
    native = paths[:10]
    if (not gold or len(set(ten))!=len(ten) or len(ten)!=len(native) or
            ten[:2]!=native[:2] or set(ten)-set(paths)):
        raise ValueError('budget drift')
    multi = len(gold)>1
    old,new = (gold.issubset(p) for p in (native,ten))
    counts.update(queries=1,multi=multi,control_all10=old,control_multi10=old and multi,
                  control_top1=bool(paths) and paths[0] in gold,pool=gold.issubset(paths),
                  all10=new,multi10=new and multi,won=new and not old,lost=old and not new,
                  multi_won=multi and new and not old,multi_lost=multi and old and not new,
                  swaps=len(set(ten)-set(native)))


def evaluate(model,binary,stream,control):
    groups = defaultdict(Counter)
    result = Counter()
    for repo,base,files,cases,work in stream:
        start = perf_counter()
        index = Index()
        index.refresh(files)
        source = history(work,base,files)
        result['index_and_history_ms'] += 1000*(perf_counter()-start)
        result['trees'] += 1
        start = perf_counter()
        inputs = list(collect(binary,files,[q for q,_ in cases]))
        result['native_all_views_and_build_ms'] += 1000*(perf_counter()-start)
        for (q,gold),(paths,row,probes) in zip(cases,inputs,strict=True):
            start = perf_counter()
            ten = infer(model,index,source,q,paths,row,probes)
            result['infer_ms'] += 1000*(perf_counter()-start)
            score(groups[repo],gold,paths,ten)
    for group in groups.values():
        result.update(group)
        result.update(better=group['won']>group['lost'],worse=group['won']<group['lost'])
    for key in ['queries','multi','control_all10','control_multi10','control_top1']:
        if result[key]!=control[key]: raise ValueError('native control drift')
    return result


def main():
    torch.set_num_threads(1)
    torch.use_deterministic_algorithms(True)
    binary = Path(sys.argv[1]).resolve(strict=True)
    out = Path(sys.argv[2])
    control = json.loads(Path('results/51619099550/summary.json').read_bytes())
    model = load()
    result = {}
    with TemporaryDirectory() as work:
        for label,source in [('reports',reports),('python',panel.samples),('subjects',subjects)]:
            result[label] = evaluate(model,binary,source(Path(work)),control[label]['files'])
            print(label,flush=True)
    (out/'summary.json').write_text(json.dumps(result,indent=2,allow_nan=False)+'\n')


if __name__=='__main__':
    try: main()
    except Exception as e:
        frame = traceback.extract_tb(e.__traceback__)[-1]
        raise SystemExit(f'{type(e).__name__} at {Path(frame.filename).name}:{frame.lineno}') from None
