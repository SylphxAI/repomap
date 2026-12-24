"""Acquire anonymous training slates; persist no text in feature arrays."""
import argparse
import json
from pathlib import Path
import tempfile
import numpy as np
import story_inputs as src
from tissue import Index,SLOTS
import training

EXPECTED = json.loads(Path(__file__).with_name('story_digest.json').read_bytes())


def extract(work,root,i):
    repo,pin,ext = src.PINS[i]
    result = {}
    index = Index()
    dest = root/str(i)
    with dest.open('xb') as f:
        for _,_,files,cases in src.scan(work,repo,pin,ext,result):
            index.refresh(files)
            q,g = cases[0]
            paths,x,m = index.slate(q)
            y = np.zeros(SLOTS+1,np.uint8)
            y[:len(paths)] = [p in g for p in paths]
            y[-1] = len(g)
            for a in (x,m,y):
                np.save(f,a,allow_pickle=False)
    if result[repo]!=EXPECTED[repo]:
        raise ValueError('training drift')
    dest.rename(dest.with_suffix('.data'))
    print('training project',i,flush=True)


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('out',type=Path)
    p.add_argument('indices',type=int,nargs='+')
    p.add_argument('--bare',type=Path)
    args = p.parse_args()
    src.check()
    for i in args.indices:
        repo,pin,ext = src.PINS[i]
        if args.bare:
            extract(args.bare/repo.replace('/','_'),args.out,i)
        else:
            with tempfile.TemporaryDirectory() as work:
                training.git(work,'init','-q','--bare','--template=')
                training.git(work,'fetch','-q','--depth=8500','--no-tags','--no-recurse-submodules',
                             '--no-auto-maintenance',f'https://github.com/{repo}.git',pin)
                extract(work,args.out,i)


if __name__=='__main__':
    main()
