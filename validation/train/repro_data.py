"""Training-only augmentation: paired pretraining slates, with and without test snippets."""
import argparse
import hashlib
import json
from pathlib import Path
import re

import numpy as np
import constellation_inputs as upstream
import lattice_data as ld
import story_inputs as src
from training import git, EXCLUDED

TEST = re.compile(r'(?:^|[/._-])(?:tests?|testing|__tests__|specs?)(?:[/._-]|$)|(?:test_|_test\b|Test\.|Tests\.|Spec\.)')


def split(changes):
    tests = [p for p in changes if TEST.search(p)]
    targets = [p for p in changes if not src.DROP.search(p)]
    if tests and targets and len(tests)+len(targets)==len(changes):
        return tests,targets


def example(directory,fix,parent,tests,changes):
    # Header fields only; request the patch by two exact blob IDs, never a pathspec.
    raw = git(directory,'diff','--no-ext-diff','--no-textconv','--no-renames','--no-abbrev',
              '--raw','-z',parent,fix,'--')
    fields = iter(raw.split(b'\0'))
    context = []
    for header in fields:
        if not header:
            break
        p = next(fields).decode(errors='surrogateescape')
        if p not in tests:
            continue
        _,_,old,new,status = header.split()
        if (status!=b'M' or old!=changes[p] or not upstream._SHA.fullmatch(new)):
            raise ValueError('bad pair')
        if max(int(git(directory,'cat-file','-s',oid)) for oid in (old,new))>1<<20:
            return
        patch = git(directory,'diff','--no-ext-diff','--no-textconv','--no-color','-U2',old,new)
        context.extend(lines(patch))
    text = '\n'.join(context).strip()[:2000]
    if text and not EXCLUDED.search(text) and not src.SENSITIVE.search(text):
        return text


def lines(patch):
    active = False
    for line in patch.split(b'\n'):
        if line.startswith(b'@@ '):
            active = True
        elif active and line[:1] in (b'+',b' '):
            yield line[1:].decode(errors='replace')


def scan(directory,pin,ext):
    suffixes = tuple(('.'+e).encode() for e in ext.split(','))
    chain = git(directory,'rev-list','--first-parent',f'-{upstream._LIMIT+1}',pin,'--').splitlines()
    child = dict(zip(chain[1:],chain))
    pool = [(base,q,c) for _,base,q,c in upstream._history(directory,pin,suffixes) if split(c)]
    blobs = {}
    for base,q,c in pool[-600:]:
        tests,targets = split(c)
        sample = example(directory,child[base.encode()].decode(),base,tests,c)
        if not sample:
            continue
        tree,files = upstream._snapshot(directory,base,suffixes,blobs)
        if any(tree.get(p)!=old for p,old in c.items()):
            raise ValueError('wrong parent')
        if any(b'\0' in files[p] for p in c):
            continue
        targets = {p:[] for p in targets}
        yield base,files,[(q,targets),(q+'\n\n'+sample,targets)]


def collect(directory,binary,dest,i):
    if i%4==1:
        raise ValueError('not a fitting pin')
    repo,pin,ext = src.PINS[i]
    work = directory/repo.replace('/','_')
    index = ld.Index()
    n = multi = 0
    digest = hashlib.sha256()
    with dest.open('xb') as f:
        for base,files,cases in scan(work,pin,ext):
            result = ld.cf.capture(binary,files,cases,paths_only=True)
            if not all(row['files'] for row in result):
                continue
            index.refresh(files)
            source = ld.history(work,base,files)
            for (query,g),row in zip(cases,result,strict=True):
                x,m,z = ld.align(index,source,query,row['files'],row['pairs'][0])
                y = np.asarray([int(p['path'] in g) for p in row['files']]+[len(g)])
                for a in (x,m,z,y):
                    np.save(f,a,allow_pickle=False)
            digest.update(json.dumps([base,cases]).encode()+b'\n')
            n += 1
            multi += len(cases[0][1])>1
            if n%25==0:
                print(i,n,flush=True)
    dest.with_suffix('.json').write_text(json.dumps([n,multi,digest.hexdigest()]))
    dest.rename(dest.with_suffix('.data'))
    print('done',i,n,flush=True)


if __name__=='__main__':
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('bare',type=Path)
    p.add_argument('binary',type=Path)
    p.add_argument('out',type=Path)
    p.add_argument('indices',nargs='+',type=int)
    args = p.parse_args()
    src.check()
    for i in args.indices:
        collect(args.bare,args.binary.resolve(strict=True),args.out/str(i),i)
