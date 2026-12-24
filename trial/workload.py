"""Deterministic inputs. This module and the seed stay *outside* inference containers."""
import json
from pathlib import Path
import random
from panel import LANG, sha, digest, encoded

WARM = 'initialize the workspace overview'


def cases(data, sources):
    rng = random.Random(data['seed'])
    projects = data['projects']
    for i, project in enumerate(projects):
        for j, case in enumerate(project['cases']):
            packages = [i]
            for lang in LANG:
                if lang != project['language']:
                    packages.append(rng.choice([k for k,x in enumerate(projects) if x['language']==lang]))
            rng.shuffle(packages)
            fs = {}
            for n,k in enumerate(packages):
                oldest = max(range(len(sources[k])), key=lambda c:projects[k]['cases'][c]['depth'])
                fs.update({f'p{n}/{name}':b for name,b in sources[k][j if k==i else oldest].items()})
            assert len(fs)>=100
            row = dict(id=f'L{i:02}{j}', projects=packages, files=len(fs), projection=digest(fs),
                       language=project['language'], components=case['manifests']>=2, query=case['query'],
                       gold=[f'p{packages.index(i)}/{name}' for name in case['gold']])
            yield row, fs


def scale(seed):
    rng = random.Random(seed)
    files = {}
    def symbol():
        return 'v'+rng.randbytes(9).hex()
    for f in range(500):
        lines = []
        prev = 'Math.round'
        for i in range(100):
            name = symbol()
            lines.extend([f'export function {name}(x: number): number {{',
                          f'  const base = {prev}(x);',f'  const next = base + {f+i+3};',
                          f'  const factor = {i+1};','  const limit = factor * 2;',
                          '  const gap = Math.abs(next - limit);','  const lower = Math.min(next, limit);',
                          '  const upper = Math.max(next, limit);','  return gap + lower + upper;', '}'])
            prev = name
        files[f'm{f//25:02}/u{f:03}.ts'] = ('\n'.join(lines)+'\n').encode()
    assert sum(sum(bool(s.strip()) for s in src.splitlines()) for src in files.values()) == 500000
    path = rng.choice(list(files))
    source = files[path].decode()
    prefix, end = source.rsplit('export function ',1)
    edits = []
    for n in range(100):
        query = symbol()
        new = prefix+'export function '+query+'('+end.split('(',1)[1]
        edits.append(dict(id=f'E{n:02}', query=query, buffer={'path':path,'source':new}))
    assert len({x['query'] for x in edits})==100
    return files, edits


def schedule(panel, sources):
    fs, edits = scale(panel['seed'])
    return dict(localization=[row for row,_ in cases(panel,sources)],
                scale=dict(projection=digest(fs), files=len(fs), loc=500000, requests=sha(encoded(edits)),
                           edits=[dict(id=e['id'],query=e['query'],source=sha(e['buffer']['source'].encode()),
                                       gold=[e['buffer']['path']]) for e in edits]))
