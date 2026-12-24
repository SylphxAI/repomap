"""Retain the measurements, not CPython code or model transcripts."""
import hashlib
import json
from pathlib import Path
import sys


def digest(data):
    return hashlib.sha256(data).hexdigest()


def save(src, dest):
    raw = (src / 'raw.jsonl').read_bytes()
    dest.mkdir(exist_ok=True)
    rows = []
    for line in raw.splitlines():
        event = json.loads(line)
        if 'error' in event:
            raise ValueError('incomplete trial')
        row = {k:event[k] for k in ('id', 'arm', 'ms', 'status', 'seen', 'tokens', 'verdict') if k in event}
        if 'usage' in event:
            row['usage'] = {k:event['usage'][k] for k in ('prompt_tokens','completion_tokens','total_tokens')}
            row['prompt_sha256'] = digest(json.dumps(event['request']['messages'],sort_keys=True).encode())
            row['answer_sha256'] = digest(event['answer'].encode())
        rows.append(row)
    if len(rows) != 80:
        raise ValueError('incomplete trial')
    result = dict(raw_sha256=digest(raw),manifest=json.loads((src / 'manifest.json').read_bytes()),rows=rows)
    (dest / 'measurements.json').write_text(json.dumps(result, indent=2)+'\n')


if __name__ == '__main__':
    save(Path(sys.argv[1]),Path(sys.argv[2]))
