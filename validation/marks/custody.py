"""D+ custodian, no identifiers or upstream contents in logs. Frozen imports from reads/."""
import ast
import concurrent.futures as cf
import datetime as dt
import json
import os
from pathlib import Path
import subprocess as sp
import sys

HERE = Path(__file__).resolve().parent
TRAIN = HERE.parent / 'train'
sys.path.insert(0, str(HERE.parent / 'reads'))
import collect as c
from collect import digest, encode, git, require
from replay import recover

N = 96


def inventory():
    blocked, _ = c.exclusions()
    tracked = []
    for rev in ('64c482d0466d8b4084b1f957797d01667e4be3c6', '40bbf26071f091a1e371fa2a95e0f1cec50ca865'):
        tree = git(HERE, 'ls-tree', '--full-tree', '-rz', rev)
        blobs = {line.split(b'\t', 1)[0].split()[2] for line in tree.split(b'\0') if b' blob ' in line}
        tracked.extend((tree.lower(), git(HERE, 'cat-file', '--batch', data=b'\n'.join(sorted(blobs))+b'\n').lower()))
    for module in ['training', 'constellation_pins', 'story_pins', 'subject_dev', 'python_dev/panel']:
        for node in ast.parse((TRAIN / (module + '.py')).read_text()).body:
            if isinstance(node, ast.Assign) and isinstance(node.targets[0], ast.Name):
                name = node.targets[0].id
                if name in ('PINS', 'ROOTS'):
                    values = ast.literal_eval(node.value)
                    blocked.update(p.lower() for p in (values if name == 'ROOTS' else (x[0] for x in values)))
    for line in (TRAIN / 'issue/manifest.jsonl').read_text().splitlines():
        blocked.add(json.loads(line)['repo'].lower())
    for path in ('../reads/manifest.json',):
        blocked.update(x['full_name'].lower() for x in json.loads((HERE / path).read_bytes())['panel'])
    require(len(blocked) >= 145 and all(c.safe_name(x) for x in blocked))
    owners = {n.split('/')[0] for n in blocked}
    return owners, b'\n'.join(tracked)


def frame(lang):
    q = ('is:public fork:false archived:false created:2026-03-01..2026-07-31 '
         'stars:>=4 size:300..5000 language:' + lang)
    response = sp.run(['gh', 'api', '--method', 'GET', 'search/repositories', '-f', 'q=' + q,
                       '-f', 'sort=stars', '-f', 'order=desc', '-f', 'per_page=80'],
                      check=True, capture_output=True, timeout=60)
    keys = ('id', 'full_name', 'language', 'created_at', 'size', 'stargazers_count')
    data = json.loads(response.stdout)
    require(not data['incomplete_results'])
    items = [dict({k: x[k] for k in keys}, owner_id=x['owner']['id'])
             for x in data['items']
             if x['language'] == lang and not x['fork'] and not x['archived']
             and not x['private'] and not x['disabled'] and x['visibility'] == 'public'
             and '2026-03' <= x['created_at'][:7] <= '2026-07' and 300 <= x['size'] <= 5000
             and x['stargazers_count'] >= 4 and c.safe_name(x['full_name'])]
    return sorted(items, key=lambda a: (-a['stargazers_count'], a['full_name']))


def discover(root):
    require(not (HERE / 'SEAL.json').exists())
    owners, tracked = inventory()
    root.mkdir()
    with cf.ThreadPoolExecutor(4) as pool:
        pages = list(pool.map(frame, c.LANG))
    (root / 'frame.json').write_bytes(encode(pages))
    clean = [[x for x in page if x['full_name'].lower().split('/')[0] not in owners
              and x['full_name'].lower().encode() not in tracked] for page in pages]
    queues = c.eligible(clean)
    panel, ids, logins, languages = [], set(), set(), set()
    print('frame', sum(map(len, pages)), 'eligible pool', sum(map(len, queues)), flush=True)
    with cf.ThreadPoolExecutor(6) as pool:
        while any(queues) and len(panel) < N:
            pending = {i for i, q in enumerate(queues) if q}
            accepted = {}
            while pending:
                batch = [(i, queues[i].pop(0)) for i in sorted(pending)]
                futures = [pool.submit(c.inspect, root / str(x['id']), x) for i, x in batch]
                for (i, x), future in zip(batch, futures):
                    result = future.result()
                    login = x['full_name'].split('/')[0].lower()
                    if not isinstance(result, str) and x['owner_id'] not in ids and login not in logins:
                        ids.add(x['owner_id'])
                        logins.add(login)
                        accepted[i] = (result, x)
                    if not queues[i] or i in accepted:
                        pending.remove(i)
            for i, (pin, x) in sorted(accepted.items()):
                if len(panel) == N:
                    break
                languages.add(i)
                (root / str(x['id'])).rename(root / f'r{len(panel)+1:02}')
                panel.append(dict(pin=pin, language=c.LANG[i], created=x['created_at'][:10]))
            print('accepted', len(panel), 'languages', len(languages), flush=True)
    require(len(panel) == N and len(languages) >= 13)
    manifest = encode(dict(panel=panel, frame=digest(encode(pages))))
    (root / 'manifest.json').write_bytes(manifest)
    model = json.loads((HERE.parent / 'reads/SEAL.json').read_bytes())
    seal = dict(study='D+ marks', manifest_sha256=digest(manifest),
                model_q8_sha256=model['model_q8_sha256'], vocab_sha256=model['vocab_sha256'],
                projects=N, primary_languages=len(languages), owners=N,
                subjects=sum(len(x['pin']['tasks']) for x in panel), utc=dt.datetime.now(dt.timezone.utc).isoformat())
    with (HERE / 'SEAL.json').open('xb') as f:
        f.write(encode(seal))
    print('sealed', digest(manifest), flush=True)


def checked(root):
    seal = json.loads((HERE / 'SEAL.json').read_bytes())
    raw = (root / 'manifest.json').read_bytes()
    require(digest(raw) == seal['manifest_sha256'])
    panel = json.loads(raw)['panel']
    require(len(panel) == len({x['pin']['full_name'].split('/')[0].lower() for x in panel}) == N)
    require(13 <= len({x['language'] for x in panel}) == seal['primary_languages'])
    require(all(x['language'] in c.LANG and '2026-03-01' <= x['created'] <= '2026-07-31' for x in panel))
    require(all(len(x['pin']['tasks']) == 5 for x in panel))
    return seal, panel


def restore(root):
    require((HERE / 'RETIRED.md').is_file())
    _, panel = checked(HERE)
    root.mkdir()
    with cf.ThreadPoolExecutor(4) as pool:
        jobs = [pool.submit(recover, root, i, x['pin']) for i, x in enumerate(panel)]
        for job in jobs:
            job.result()
    (root / 'manifest.json').write_bytes((HERE / 'manifest.json').read_bytes())
    print('restored', N, 'projects')


if __name__ == '__main__':
    os.umask(0o077)
    try:
        {'discover':discover, 'restore':restore}[sys.argv[1]](Path(sys.argv[2]).resolve())
    except Exception as exc:
        print('stopped:', type(exc).__name__)
        sys.exit(1)
