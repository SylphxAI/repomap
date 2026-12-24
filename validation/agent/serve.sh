#!/bin/bash
# Pinned Linux x86_64 CPU release and official GGUF. No Python model code.
set -euo pipefail
cd "$(dirname "$0")"
mkdir -p .local
cd .local
fetch() {
    if [[ ! -e $1 ]]; then
        curl -q --proto '=https' --proto-redir '=https' -fsSL --retry 2 -o "$1.part" "$3"
        echo "$2  $1.part" | sha256sum -c -
        mv "$1.part" "$1"
    fi
    echo "$2  $1" | sha256sum -c -
}
fetch llama.tar.gz 8b2d4ac1c4d03bf7b31e847bc091919c155cc63f5ec5f1d0d744651b6c680316 \
    https://github.com/ggml-org/llama.cpp/releases/download/b13678/llama-b13678-bin-ubuntu-x64.tar.gz
fetch coder15.gguf cc324af070c2ecbfd324a30884d2f951a7ff756aba85cb811a6ec436933bb046 \
    https://huggingface.co/Qwen/Qwen2.5-Coder-1.5B-Instruct-GGUF/resolve/f86cb2c1fa58255f8052cc32aeede1b7482d4361/qwen2.5-coder-1.5b-instruct-q4_k_m.gguf
server=$(mktemp -d ./cpu.XXXXXXXX)
tar -xzf llama.tar.gz -C "$server"
exec env -i PATH=/usr/bin:/bin HOME="$PWD" "$server/llama-b13678/llama-server" \
    -m coder15.gguf --alias local-coder --host 127.0.0.1 --port 18340 --offline \
    --no-webui --no-jinja -ngl 0 -t 8 -tb 8 -np 1 -c 4096 --cache-ram 0 -s 3840
