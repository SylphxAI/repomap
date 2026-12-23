# Shared search under load

Use Python 3.9+ on Linux or macOS. Put clean checkouts of `rust-analyzer` and
`django` at their [pinned revisions](search/repos.json) in a separate corpus
directory. The diagnostic reads their source without building either project.
Run these commands from the root of repomap.

```sh
cargo build --release --locked
./target/release/repomap model
python3 -B scripts/bench_load.py --corpus /path/to/corpus --prepare --arm both --out tasks.json
python3 -B scripts/bench_load.py --corpus /path/to/corpus --binary ./target/release/repomap \
    --arm both --rounds 4 --out load.json
```

Add `--baseline /path/to/older/repomap` for a second build supporting
`share`. Use `--repo django --rounds 1` for a smoke run.

Eight MCP clients start together after a warmup. One server with eight Rayon
workers and eight stdio bridges alternates with eight independent processes
using one Rayon worker each. Each batch starts fresh processes with an
existing disk index. Both modes must return identical ordered hits per query
on a given build. Changes between versions are recorded separately.

* **novel** uses 480 distinct prompts per repository per batch. Each client
  submits 30 function names and 30 other names expanded into words with a
  module hint. These generated queries measure throughput. They have no
  relevance labels.
* **repeat** cycles through 15 annotated queries six times per client. Keep
  this workload separate when reporting the effect of reuse.

Compare per-round throughput ratios, p95 latency and memory together.
Throughput includes client decoding and digest checks. Latency ends at
JSON-RPC decoding. The RSS snapshot includes bridges and can count shared
pages multiple times. It excludes the controller and misses indexing peaks.
Linux also reports PSS when available. Repeat with an idle machine to check
sensitivity to background work.
