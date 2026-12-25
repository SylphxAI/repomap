"""One fixed, expanded-pool model on development panels. No label inputs."""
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
from lattice_data import Index, history
from union_fit import Model, allocate, lf, readout
from union_data import collect, features


def load():
    p = Path('union/model.npz')
    if sha256(p.read_bytes()).hexdigest()!='221b1fadf75e81704d3bb02b776cc3f16115d6490bc84cc4f8c5e656d922f1e7':
        raise ValueError('fit drift')
    model = Model()
    with np.load(p,allow_pickle=False) as data:
        model.load_state_dict({k:torch.from_numpy(a) for k,a in data.items()},strict=True)
    return model.eval()


@torch.inference_mode()
def infer(model,idx,source,query,row,partial,orders):
    n = len(row['files'])
    if not n:
        return [],[],[]
    paths,arrays = features(idx,source,query,row,partial,orders)
    t = len(paths)
    x,m,z,v,_,p,a = allocate(1)
    x[0,:t],m[0,:t,:min(lf.LEADS,t)],z[0,:t],p[0,:t],a[0,:t] = arrays
    v[0,:t] = True
    scores = model(*(torch.from_numpy(b) for b in (x,m,z,v,p,a)))
    full,restricted,keep = readout(scores,torch.from_numpy(v),torch.from_numpy(v & (x[...,0]<100)))
    def selected(ids):
        return [paths[i] for i in ids[keep].tolist()]
    return paths,selected(full),selected(restricted)


def score(counts,labels,native,paths,ten,restricted):
    gold = set(labels)
    base = native[:10]
    if not gold or paths[:len(native)]!=native or len(set(paths))!=len(paths):
        raise ValueError('bad slate')
    for chosen,pool in [(ten,paths),(restricted,native)]:
        if (len(set(chosen))!=len(chosen) or len(chosen)!=len(base) or
                chosen[:2]!=base[:2] or set(chosen)-set(pool)):
            raise ValueError('budget drift')
    multi = len(gold)>1
    old,new,limited = (gold.issubset(p) for p in (base,ten,restricted))
    counts.update(queries=1,multi=multi,control_all10=old,control_multi10=old and multi,
                  control_top1=bool(base) and base[0] in gold,native_pool=gold.issubset(native),
                  union_pool=gold.issubset(paths),outside_selected=len(set(ten)-set(native)),
                  all10=new,multi10=new and multi,won=new and not old,lost=old and not new,
                  restricted_all10=limited,restricted_multi10=limited and multi,
                  vs_restricted_won=new and not limited,vs_restricted_lost=limited and not new)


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
        for (q,gold),(row,partial,orders) in zip(cases,inputs,strict=True):
            start = perf_counter()
            paths,ten,limited = infer(model,index,source,q,row,partial,orders)
            result['infer_ms'] += 1000*(perf_counter()-start)
            score(groups[repo],gold,[s['path'] for s in row['files']],paths,ten,limited)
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
