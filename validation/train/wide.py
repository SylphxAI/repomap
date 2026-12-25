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


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('bare',type=Path)
    p.add_argument('binary',type=Path)
    p.add_argument('out',type=Path)
    p.add_argument('indices',nargs='+',type=int)
    args = p.parse_args()
    check()
    args.binary = args.binary.resolve(strict=True)
    for i in args.indices:
        data.extract(args,i,PINS,EXPECTED)


if __name__=='__main__':
    main()
