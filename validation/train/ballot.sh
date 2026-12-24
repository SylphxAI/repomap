#!/bin/bash
# Explicit opt-in local inference, no prompt or response logs in artifacts.
set -euo pipefail
work=$(mktemp -d "${RUNNER_TEMP:?}/ballot.XXXXXXXX")
cd "$work"
fetch() {
    curl -q --proto '=https' --proto-redir '=https' -fsSL --retry 3 -o "$1" "$3"
    echo "$2  $1" | sha256sum -c -
}
fetch llama.tar.gz 8b2d4ac1c4d03bf7b31e847bc091919c155cc63f5ec5f1d0d744651b6c680316 \
    https://github.com/ggml-org/llama.cpp/releases/download/b13678/llama-b13678-bin-ubuntu-x64.tar.gz
fetch m.gguf 14466f9d658bf4a79f96c3f3f22759707c291cac4e62fea625e80c7d32169991 \
    https://huggingface.co/TheBloke/Mistral-7B-Instruct-v0.1-GGUF/resolve/731a9fc8f06f5f5e2db8a0cf9d256197eb6e05d1/mistral-7b-instruct-v0.1.Q4_K_M.gguf
tar -xzf llama.tar.gz
env -i PATH=/usr/bin:/bin HOME="$work" llama-b13678/llama-server -m m.gguf --alias local \
    --host 127.0.0.1 --port 19347 --offline --no-webui --no-jinja -ngl 0 -t 4 -tb 4 -np 1 \
    -c 2048 --cache-ram 0 -s 3840 > server.log 2>&1 &
server=$!
trap 'kill "$server" || true' EXIT
curl -fs --retry-connrefused --retry 15 --retry-delay 2 --max-time 10 http://127.0.0.1:19347/health >/dev/null
cd - >/dev/null
BALLOT=1 python -B -m unittest -v test_ballot
python -B ballot_eval.py target/release/repomap-features out "$1"
