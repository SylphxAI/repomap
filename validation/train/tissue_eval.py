"""Frozen report model. Compare to the same native path slates as Story."""
import json
from pathlib import Path
import sys
from tempfile import TemporaryDirectory
import traceback

import numpy as np
import torch

import story_eval as ev
import tissue
from tissue_fit import Ranker


def load():
    model = Ranker()
    with np.load('tissue/terms.npz',allow_pickle=False) as data:
        model.load_state_dict({k:torch.from_numpy(v) for k,v in data.items()}, strict=True)
    return model.eval()


@torch.inference_mode()
def infer(model,x,m):
    n = int(x[:,0].sum())
    scores = model(torch.from_numpy(x[None]),torch.from_numpy(m[None]))[0,:n]
    if not torch.isfinite(scores).all():
        raise ValueError('invalid prediction')
    return scores.numpy()


def main():
    binary = Path(sys.argv[1]).resolve(strict=True)
    out = Path(sys.argv[2])
    prior = json.loads(Path('results/51619099550/summary.json').read_bytes())
    result = {}
    torch.set_num_threads(1)
    model = load()
    with TemporaryDirectory() as scratch:
        root = Path(scratch)
        for title,fn in [('reports',ev.reports),('python',ev.panel.samples),('subjects',ev.subjects)]:
            result[title] = ev.evaluate(model,binary,fn(root),prior[title]['files'],
                                        index=tissue.Index,infer=infer)
            print(title,flush=True)
    (out/'summary.json').write_text(json.dumps(result,indent=2,allow_nan=False)+'\n')


if __name__=='__main__':
    try:
        main()
    except Exception as e:
        frame = traceback.extract_tb(e.__traceback__)[-1]
        raise SystemExit(f'{type(e).__name__} at {Path(frame.filename).name}:{frame.lineno}') from None
