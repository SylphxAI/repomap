#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."
for path in formal formal/resolver formal/resolver/.lake; do
  [[ ! -L $path ]] || exit 1
done
cd formal/resolver
[[ -z $(find . -type l -print -quit) && ! -e lakefile.lean ]]
sha256sum -c <<'HASH'
ea45d6252fbf619f6b8098864edcae401260e74d6689f8cccc5f9b6804f961b8  lakefile.toml
9076a87252210ead94352462439c29a779c0bb76cb35fc6c6cc34fd8c4fed14c  lake-manifest.json
HASH
[[ $(cat lean-toolchain) == leanprover/lean4:v4.37.1 ]]
python3 - <<'PY'
import pathlib, re
spec = pathlib.Path('ResolverSpec.lean').read_text()
# This small proof module needs only plain literals and single-line comments.
code = re.sub(r'--.*', '', spec)
if '/-' in code or re.search(r'\b(IO|Lean|Lake|sorry|admit|axiom|unsafe|native_decide|run_cmd|macro|elab|implemented_by)\b|#(?!print axioms )|!"', code):
    raise SystemExit('unexpected proof construct')
if re.findall(r'\bimport\s+(\S+)', code) != ['Std']:
    raise SystemExit('unexpected dependency')
for pattern in [r'\b(?:theorem|lemma)\s+(\S+)', r'#print axioms (\S+)']:
    if sorted(re.findall(pattern, code)) != ['miss', 'priority', 'soundChoice']:
        raise SystemExit('unexpected theorem set')
PY
lake build resolver-oracle
lake env lean -DwarningAsError=true Obligations.lean
report=$(lake env lean -DwarningAsError=true ResolverSpec.lean)
printf '%s\n' "$report"
python3 - "$report" <<'PY'
import re, sys
pending = {'miss', 'priority', 'soundChoice'}
for row in sys.argv[1].splitlines():
    m = re.fullmatch(r"'([^']+)' depends on axioms: \[(.*)\]", row)
    if not m or set(m[2].split(', ')) - {'propext', 'Classical.choice', 'Quot.sound'}:
        raise SystemExit('unexpected axiom report: ' + row)
    pending.remove(m[1])
if pending:
    raise SystemExit('missing reports: ' + str(pending))
PY
export RESOLVER_ORACLE="$PWD/.lake/build/bin/resolver-oracle"
log=$(mktemp)
trap 'rm -f "$log"' EXIT
cargo test --locked --manifest-path ../../Cargo.toml -p sylphx-repomap-core --features lean-oracle --test lean_differential -- relative_js_resolution --exact --nocapture 2>&1 | tee "$log"
grep -Fx '10004 relative JS resolutions matched' "$log"
grep -F 'test result: ok. 1 passed; 0 failed; 0 ignored;' "$log"
