"""Expand Story by 11 projects; cross-fit additions without changing Lattice."""
import argparse
from collections import Counter
from hashlib import sha256
import json
from pathlib import Path

import torch
import lattice_data as data
import lattice_fit as fit


ROOT = Path(__file__).parent
PINS = json.loads((ROOT/'wide_pins.json').read_bytes())
EXPECTED = json.loads((ROOT/'wide_digest.json').read_bytes())
GROUPS = ((1,2,3,4,8,9),(0,5,6,7,10))


def check():
    data.cf.src.check(extra=PINS)
    if (set(EXPECTED)!={r for r,_,_ in PINS}
            or sorted(sum(GROUPS,()))!=list(range(len(PINS)))):
        raise ValueError('incomplete sample')


def join(story, blocks, control=False):
    n = sum(len(b[0]) for b in blocks)
    if control:
        rng = torch.Generator().manual_seed(3840)
        ix = torch.randperm(len(story[0]),generator=rng)[:n]
        if len(ix)!=n:
            raise ValueError('control size mismatch')
        blocks = [tuple(x[ix] for x in story)]
    return tuple(torch.cat(items,dim=0) for items in zip(story,*blocks,strict=True))


def screen(story_dir,wide_dir):
    check()
    torch.set_num_threads(4)
    torch.use_deterministic_algorithms(True)
    expected = json.loads((ROOT/'lattice/screen.json').read_bytes())['digests']
    for i in range(len(data.cf.PINS)):
        if sha256((story_dir/f'{i}.data').read_bytes()).hexdigest()!=expected[str(i)]:
            raise ValueError('story drift')
    story = fit.read(story_dir,range(len(data.cf.PINS)))
    model = fit.fit(story,'joint')
    digests = {str(i):sha256((wide_dir/f'{i}.data').read_bytes()).hexdigest()
               for i in range(len(PINS))}
    blocks = [fit.decode(wide_dir,[i],fit.allocate(EXPECTED[r][0]))
              for i,(r,_,_) in enumerate(PINS)]
    folds, combined = [], Counter()
    for held,train in (GROUPS,GROUPS[::-1]):
        extra = [blocks[i] for i in train]
        models = {'story':model,
                  'repeat':fit.fit(join(story,extra,control=True),'joint'),
                  'joint':fit.fit(join(story,extra),'joint')}
        stats = Counter()
        for i in held:
            stats.update(fit.screen(blocks[i],models))
            n,multi = EXPECTED[PINS[i][0]][:2]
            stats.update(projects=1,queries=n,multi=multi)
        combined.update(stats)
        folds.append(dict(held=held,fit_extra=sum(len(b[0]) for b in extra),stats=stats))
    return dict(story=len(story[0]),digests=digests,folds=folds,held=combined)


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--screen',action='store_true',help='STORY_DATA WIDE_DATA REPORT')
    p.add_argument('bare',type=Path)
    p.add_argument('binary',type=Path)
    p.add_argument('out',type=Path)
    p.add_argument('indices',nargs='*',type=int)
    args = p.parse_args()
    if args.screen:
        if args.indices or args.out.exists():
            p.error('screen needs exactly two input directories and a new file')
        report = screen(args.bare,args.binary)
        with args.out.open('x') as out:
            out.write(json.dumps(report,indent=2,allow_nan=False)+'\n')
        return
    if not args.indices:
        p.error('provide extraction indices')
    check()
    args.binary = args.binary.resolve(strict=True)
    for i in args.indices:
        data.extract(args,i,PINS,EXPECTED)


if __name__=='__main__':
    main()
