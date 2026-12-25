#!/usr/bin/env bash
set -euo pipefail

[[ $(uname -sm) == 'Linux x86_64' ]] || { echo 'Expected x86-64 Linux' >&2; exit 1; }
[[ ! -v CARGO_ENCODED_RUSTFLAGS ]] || { echo 'CARGO_ENCODED_RUSTFLAGS would override Wild' >&2; exit 1; }

wild=0.11.0
sccache=0.23.0
# Keep the absolute paths in Cargo fingerprints stable between runs.
bin="$RUNNER_TEMP/ci-rust-$wild-$sccache"
mkdir -m 700 "$bin"
cd "$bin"

fetch() {
  local release=$1 archive=$2 sha=$3 member=$4 tool=$5
  curl --proto '=https' -fsSL --retry 3 --max-time 60 \
    "https://github.com/$release/$archive.tar.gz" -o "$archive.tar.gz"
  echo "$sha  $archive.tar.gz" | sha256sum --check -
  tar -xOzf "$archive.tar.gz" "$archive/$member" > "$tool"
  chmod +x "$tool"
  "./$tool" --version
}

fetch "wild-linker/wild/releases/download/$wild" "wild-linker-$wild-x86_64-unknown-linux-gnu" \
  25012a78de164686f552b7703b5d0223adab4829c79cd1fb351108221d61c7d8 wild ld.wild &
wild_pid=$!
fetch "mozilla/sccache/releases/download/v$sccache" "sccache-v$sccache-x86_64-unknown-linux-musl" \
  14a7dbbc66390341a5107c442d01e2c79b384d9730eaa5e480c7fbb75133fecb sccache sccache
wait "$wild_pid"

echo "$bin" >> "$GITHUB_PATH"
{
  echo "RUSTFLAGS=-C linker=clang -C linker-features=-lld -C link-arg=--ld-path=$bin/ld.wild"
  echo "RUSTC_WRAPPER=$bin/sccache"
  echo "SCCACHE_SERVER_UDS=$bin/server.sock"
  echo 'CARGO_INCREMENTAL=0'
  # If the server dies, a credential-less restart must not select disk caching.
  echo 'SCCACHE_GHA_ENABLED=on'
} >> "$GITHUB_ENV"
