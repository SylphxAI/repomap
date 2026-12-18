"""Enforce the Rust file limit, counting blank and unterminated lines."""

import os
import subprocess
from pathlib import Path

LIMIT = 500


def main():
    paths = subprocess.check_output([
        'git', 'ls-files', '-z', '--cached', '--others', '--exclude-standard', '--', '*.rs',
    ])
    failed = False
    for name in sorted(set(os.fsdecode(paths).split('\0')) - {''}):
        path = Path(name)
        if not path.is_file():
            continue
        with path.open('rb') as source:
            count = sum(1 for _ in source)
        if count > LIMIT:
            print(f'{name}: {count} lines (limit {LIMIT}); split this module')
            failed = True
    return int(failed)


if __name__ == '__main__':
    raise SystemExit(main())
