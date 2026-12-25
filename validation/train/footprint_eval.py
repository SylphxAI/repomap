"""One fixed footprint model on open development reports."""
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
from footprint_fit import Model, lf
from footprint import differences, design, WIDTH
from perturb_eval import score
from run import capture


def load():
    p = Path('footprint/model.npz')
    if sha256(p.read_bytes()).hexdigest()!='667c09d5b958d76ec93d18e80649f4e31395c4f74234595c25b14970a0f04b99':
        raise ValueError('fit drift')
    model = Model(False)
    with np.load(p,allow_pickle=False) as data:
        model.load_state_dict({k:torch.from_numpy(a) for k,a in data.items()},strict=True)
    return model.eval()


@torch.inference_mode()
def infer(model,idx,source,changes,files,query,row):
    paths = [s['path'] for s in row['files']]
    n = len(paths)
    if not n:
        return paths,[]
    x,m,z,v,_ = lf.allocate(1)
    p = np.zeros((1,2,lf.SLOTS,WIDTH),np.float32)
    x[0,:n],m[0,:n,:min(lf.LEADS,n)],z[0,:n] = align(idx,source,query,row['files'],row['pairs'][0])
    v[0,:n] = True
    p[0,:,:n] = design(changes,query,files,paths,{})
    scores = model(*(torch.from_numpy(a) for a in (x,m,z,v,p)))
    order = lf.order(scores,torch.from_numpy(v))[0,:n]
    return paths,[paths[i] for i in order.tolist()]


def evaluate(model,binary,stream,control):
    groups = defaultdict(Counter)
    result = Counter()
    prev,cache = None,{}
    for repo,base,files,cases,work in stream:
        start = perf_counter()
        if repo!=prev:
            cache,prev = {},repo
        index = Index()
        index.refresh(files)
        source = history(work,base,files)
        changes = differences(work,base,files,cache)
        result['index_and_history_ms'] += 1000*(perf_counter()-start)
        result['trees'] += 1
        start = perf_counter()
        inputs = capture(binary,files,[(q,{}) for q,_ in cases],paths_only=True)
        result['native_and_build_ms'] += 1000*(perf_counter()-start)
        for (q,gold),row in zip(cases,inputs,strict=True):
            start = perf_counter()
            paths,ten = infer(model,index,source,changes,files,q,row)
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
