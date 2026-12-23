"""Check Kani 0.68 regular output; terse summaries omit assertion reachability."""
from pathlib import Path
import re
import sys

# Match the actual proof claims, not incidental arithmetic and library checks.
claims = {
    'exact_map_budget': 'budget::fits(chars, note, tokens) == capacity >= chars as u128 && capacity - chars as u128 >= note as u128',
    'fixture_directory_boundary': 'containment::under(file, dir) == expected',
    'resolver_stem_utf8': 'stem::strip_ext(file) == &file[..end]',
}
summary = 'Complete - 3 successfully verified harnesses, 0 failures, 3 total.'
remaining = set(claims)
current = None
proved = False
complete = False

# Split only at record boundaries: descriptions can wrap across lines.
report = Path(sys.argv[1]).read_text()
for record in re.split(r'(?m)(?=^(?:Checking harness |Check |VERIFICATION:-|Complete -))', report)[1:]:
    header = record.partition('\n')[0]
    if complete:
        raise SystemExit(f'evidence after Kani completion: {header}')
    if header.startswith('Checking harness '):
        match = re.fullmatch(r'Checking harness (\w+)\.\.\.', header)
        if current or not match or match[1] not in remaining:
            raise SystemExit(f'unexpected Kani harness: {header}')
        current = match[1]
        proved = False
    elif header.startswith('Check '):
        statuses = re.findall(r'(?m)^\s*- Status: (.*)$', record)
        if not current or statuses not in (['SUCCESS'], ['UNREACHABLE']):
            raise SystemExit(f'invalid Kani check: {header} {statuses}')
        description = ' '.join(record.split())
        if f'- Description: "assertion failed: {claims[current]}"' in description:
            if proved or statuses != ['SUCCESS'] or not re.fullmatch(
                rf'Check \d+: {current}\.assertion\.\d+', header
            ):
                raise SystemExit(f'invalid Kani proof: {header}')
            proved = True
    elif header.startswith('VERIFICATION:-'):
        if not current or not proved or header != 'VERIFICATION:- SUCCESSFUL':
            raise SystemExit(f'missing or failed Kani proof for {current}: {header}')
        remaining.remove(current)
        current = None
    elif header != summary or remaining:
        raise SystemExit(f'unexpected Kani completion: {header}')
    else:
        complete = True

if not complete:
    raise SystemExit('missing Kani completion')
