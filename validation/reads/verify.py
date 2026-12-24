"""Verify recorded receipts without network access or displaying any cases."""
import json
import re
import sys
from pathlib import Path

from collect import HERE, HEX, OID, digest, encode, require, safe_name
from score import ARMS, score


def audit(root):
    published = (HERE / 'RETIRED.md').read_text()
    hashes = re.findall(r'^([0-9a-f]{64})  (\w+\.jsonl?)$', published, re.M)
    require(len(hashes) == 3)
    for expected, filename in hashes:
        require(digest((HERE / filename).read_bytes()) == expected)
    raw = (root / 'manifest.json').read_bytes()
    require(digest(raw) == json.loads((HERE / 'SEAL.json').read_bytes())['manifest_sha256'])
    envelope = json.loads(raw)
    require(set(envelope) == {'panel', 'frame'} and HEX.fullmatch(envelope['frame']))
    panel = envelope['panel']
    require(len(panel) == len({x['full_name'].lower().split('/')[0] for x in panel}) == 48)
    for pin in panel:
        require(set(pin) == {'full_name', 'head', 'tasks'} and len(pin['tasks']) == 5)
        require(safe_name(pin['full_name']) and OID.fullmatch(pin['head']))
        for task in pin['tasks']:
            require(set(task) == {'commit', 'parent', 'query', 'targets', 'snapshot'})
            require(OID.fullmatch(task['commit']) and OID.fullmatch(task['parent']))
            require(all(HEX.fullmatch(task[k]) for k in ('query', 'targets', 'snapshot')))
    rows = [json.loads(line) for line in (root / 'results.jsonl').read_bytes().splitlines()]
    for i, row in enumerate(rows):
        require(set(row) == {'id', 'repo', 'cohort', 'gold', *ARMS})
        require(row['repo'] == f'r{i // 5 + 1:02}' and row['cohort'] == 'ABC'[i // 80])
        for file, ranges in row['gold'].items():
            require(re.fullmatch('f[0-9]{6}', file))
            require(all(type(a) is type(b) is int and 1 <= a <= b for a, b in ranges))
        for arm in ARMS:
            data = row[arm]
            if 'error' in data:
                require(set(data) == {'error'} and re.fullmatch('[A-Za-z0-9_]+', data['error']))
                continue
            extra = {'client_ms'} if arm == 'candidate' else set()
            require(set(data) == {'first_ms', 'trial_ms', 'rss_samples_mib', 'trials', *extra})
            for trial in data['trials']:
                for file, a, b in trial:
                    require(re.fullmatch('f[0-9]{6}', file))
                    require(type(a) is type(b) is int and 1 <= a <= b)
    measured = score(rows)
    require(encode(measured) == (root / 'aggregate.json').read_bytes())
    print('verified manifest, 240 opaque pairs, aggregate and bootstrap')
    if root != HERE:
        original = json.loads((HERE / 'aggregate.json').read_bytes())
        for report in (measured, original):
            for group in [report['overall'], *report['cohorts'].values()]:
                for arm in ARMS:
                    del group[arm]['timing']
        require(measured == original)
        print('all aggregate fields except timing/RSS identical to original')
        saved = (HERE / 'results.jsonl').read_bytes().splitlines()
        require(len(saved) == len(rows))
        for row, raw in zip(rows, saved):
            recorded = json.loads(raw)
            for item in (row, recorded):
                for arm in ARMS:
                    item[arm] = item[arm].get('trials', item[arm])
            require(row == recorded)
        print('all recorded trials identical to original')


if __name__ == '__main__':
    try:
        audit(Path(sys.argv[1]).resolve() if len(sys.argv) > 1 else HERE)
    except Exception as exc:
        print('verification failed:', type(exc).__name__)
        sys.exit(1)
