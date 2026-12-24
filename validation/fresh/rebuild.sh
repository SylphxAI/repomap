#!/usr/bin/env bash
# Build only trusted product sources from exact Git commits. Never build the panel.
set -euo pipefail
umask 077
cd "$(dirname "$0")"
test -f RETIRED.md
mkdir -p target
mkdir target/rebuilt
stage=$(realpath target/rebuilt)
{
  rustc -Vv
  cargo -V
  git --version
  python3 -V
} >"$stage/toolchain.txt"
for arm in prior candidate; do
  case $arm in
    prior) ref=f1ae924b00324149ce53b9a07256b5a65618d17b
           lock=cfb6efe50f931c8088c409897e85985fc6238cc9d86b30f8d9119a84ab63aac4 ;;
    candidate) ref=c8bd05b5d961421c6562faeefacefbd4ac513a51
               lock=1540f536ebbb4894b42355e87fb881b66215def62b444dd80094f26ed79e890a ;;
  esac
  mkdir "$stage/$arm-src"
  git --no-replace-objects -C ../.. archive "$ref" | tar -xf - -C "$stage/$arm-src"
  (
    cd "$stage/$arm-src"
    echo "$lock  Cargo.lock" | sha256sum --check
    cargo build --release --locked --offline --bin repomap --target-dir "$stage/build"
  ) >"$stage/$arm.log" 2>&1
  cp "$stage/build/release/repomap" "$stage/$arm"
  sha256sum "$stage/$arm" | cut -d' ' -f1 >>"$stage/executables.sha256"
done
python3 -B - <<'PY'
import re
from pathlib import Path
original = re.findall(r'`([a-f0-9]{64})`', Path('PROTOCOL.md').read_text())
rebuilt = Path('target/rebuilt/executables.sha256').read_text().split()
if len(rebuilt) != 2 or len(original) != 2:
    raise SystemExit('missing provenance')
for arm, old, new in zip(('prior', 'candidate'), original, rebuilt):
    print(arm, 'original' if new == old else 'different bytes', new)
PY
