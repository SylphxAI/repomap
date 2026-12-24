"""Preserve timing observations, not the query stream. Run on a runtime artifact."""
import hashlib
import json
from pathlib import Path
import subprocess
import sys


def archive(src, out):
    table = subprocess.check_output([sys.executable, '-B', 'scripts/runtime_report.py', src])
    load = json.loads((src / 'throughput.json').read_bytes())
    for result in load['repos'].values():
        arm = result['arms']['novel']
        arm['task_count'] = len(arm.pop('tasks'))
        for run in arm['runs']:
            run.pop('samples')
    out.mkdir()
    hashes = {}
    for key in ['snapshot.json', 'snapshot2.json', 'snapshot3.json', 'snapshot4.json', 'scale-candidate.json', 'scale-baseline.json', 'throughput.json', 'provenance.txt']:
        data = (src / key).read_bytes()
        hashes[key] = hashlib.sha256(data).hexdigest()
        if key == 'throughput.json':
            (out / 'throughput-summary.json').write_text(json.dumps(load, indent=2) + '\n')
        else:
            (out / key).write_bytes(data)
    (out / 'original-sha256.json').write_text(json.dumps(hashes, indent=2) + '\n')
    (out / 'runtime.md').write_bytes(table)


if __name__ == '__main__':
    archive(Path(sys.argv[1]), Path(sys.argv[2]))
