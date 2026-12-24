"""Rehydrate retired study pins without checkout, redirects or moving refs."""
import concurrent.futures as cf
import json
import os
import sys
from pathlib import Path

from collect import (HERE, HEX, OID, digest, encode, fetch, files_at, git, gold,
                     require, safe_name, subject)


def recover(root, index, item):
    repo = root / f'r{index + 1:02}'
    require(set(item) == {'full_name', 'head', 'tasks'} and len(item['tasks']) == 5)
    require(safe_name(item['full_name']) and OID.fullmatch(item['head']))
    fetch(repo, item['full_name'], item['head'])
    counts = []
    for task in item['tasks']:
        require(set(task) == {'commit', 'parent', 'query', 'targets', 'snapshot'})
        sha, parent = task['commit'], task['parent']
        require(OID.fullmatch(sha) and OID.fullmatch(parent))
        require(git(repo, 'rev-parse', sha + '^').decode().strip() == parent)
        require(digest(subject(repo, sha).encode()) == task['query'])
        targets = gold(repo, parent, sha)
        require(digest(encode(targets)) == task['targets'] and 1 <= len(targets) <= 5)
        counts.append(len(targets))
        require(digest(encode(files_at(repo, parent))) == task['snapshot'])
    require(counts.count(1) == 2)


def restore(root):
    require((HERE / 'RETIRED.md').is_file())
    seal = json.loads((HERE / 'SEAL.json').read_bytes())
    raw = (HERE / 'manifest.json').read_bytes()
    require(digest(raw) == seal['manifest_sha256'])
    data = json.loads(raw)
    require(set(data) == {'panel', 'frame'} and HEX.fullmatch(data['frame']))
    panel = data['panel']
    require(len(panel) == len({x['full_name'].lower().split('/')[0] for x in panel}) == 24)
    root.mkdir()
    with cf.ThreadPoolExecutor(4) as pool:
        jobs = [pool.submit(recover, root, i, x) for i, x in enumerate(panel)]
        for job in jobs:
            job.result()
    (root / 'manifest.json').write_bytes(raw)
    print('restored and verified 24 projects, 120 cases')


if __name__ == '__main__':
    os.umask(0o077)
    try:
        restore(Path(sys.argv[1]).resolve())
    except Exception as exc:
        print('stopped:', type(exc).__name__)
        sys.exit(1)
