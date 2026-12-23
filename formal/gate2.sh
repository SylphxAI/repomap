#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
python3 -B -m unittest formal/test_check_kani.py
# Overlap independent proof tools within the shared Gate 2 time budget.
verify_kani() (
  set -euo pipefail
  cargo install --locked kani-verifier --version '=0.68.0'
  cargo kani setup
  kani --version | grep -F 'Kani Rust Verifier 0.68.0 '
  kani crates/repomap-core/src/kani_proofs.rs --output-format regular | tee "$RUNNER_TEMP/kani.log"
  python3 formal/check_kani.py "$RUNNER_TEMP/kani.log"
)
verify_kani &
kani_pid=$!
curl -fsSL https://github.com/leanprover/lean4/releases/download/v4.37.1/lean-4.37.1-linux.tar.zst -o "$RUNNER_TEMP/lean.tar.zst"
echo "dd354d8f12414de3ca9c53290c70c38f4272bd6d6c9b659da24fd3438873bea1  $RUNNER_TEMP/lean.tar.zst" | sha256sum --check -
tar --zstd -xf "$RUNNER_TEMP/lean.tar.zst" -C "$RUNNER_TEMP"
export PATH="$RUNNER_TEMP/lean-4.37.1-linux/bin:$PATH"
bash formal/resolver/verify.sh
wait "$kani_pid"
