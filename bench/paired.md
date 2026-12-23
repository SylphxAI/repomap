# Performance regression diagnostics

Use two release builds with the same Rust compiler, flags, lockfile and target. Keep the old binary outside Cargo's target directory. The primary question is whether a performance-only patch changes the answers. The public scores in the docs remain CI results.

```sh
python3 -B -m unittest discover -s scripts -p 'test_bench*.py'
python3 -B -m unittest discover -s bench/graph
python3 -B -m unittest discover -s bench/localization -p test_paired_audit.py
./candidate model
python3 scripts/bench_pair.py ./base ./candidate corpus large.json --pairs 2 --repeat 3 --threads 4
python3 scripts/bench_pair.py ./base ./candidate public public.json --suite /path/to/semble/benchmarks --pairs 1 --repeat 1
python3 bench/graph/callers.py ./candidate > graph.json
python3 scripts/bench_refresh.py ./base ./candidate small-source-tree refresh.json
python3 bench/localization/paired_audit.py > historical.json
```

For each suite use a dedicated directory containing one clean Git checkout per entry of its repos.json. Use the exact name and revision. The pair runner refuses extra files, including ignored files. It never builds a corpus. Choose macOS or Linux and a trusted, static suite. Run the model command once beforehand or add `--keywords` to both pair commands. The refresh experiment needs the model. Use `--repo NAME` for diagnostics on a subset.

Each pair runs A then B, reversing the order on alternating pairs. Each binary gets a fresh temporary cache, a CLI index including cache publication, a second CLI process reading the warm cache, and a new stdio MCP server. The first query is a fixed warmup. Its time includes process start, handshake, warm-cache load and search. All subsequent times include transport and JSON-RPC envelope decoding. Results include CPU time and peak RSS for the index processes, not total machine memory. The OS page cache is not reset. The reported p95 uses nearest rank. Repetitions are not independent queries. A new pair can encounter different thermal and system load. Run more pairs and isolate hardware before publication.

The script checks the model, cache counts, graph sizes and a SHA-256 digest of every ordered top-10 hits array, including scores and snippets. It exits unsuccessfully on drift. A changed hash can also signal nondeterminism. Do not use this equality gate for intentional quality changes. Preserve per-query scores and use a held-out paired evaluation. The scorer awards at most one gain at a given rank, as in Semble. Re-score old predictions before comparing datasets with overlapping labels.

The refresh script copies a small source-only tree to temporary storage, adds a TypeScript function and repeatedly renames it. One or four MCP processes share the cache. Each polls every 50 ms plus search time until the new symbol is first. The old symbol must no longer be first for its name. First-answer time starts before process launch with facts already cached. It checks coverage and cache reuse on reopen. This is a time-to-visibility test, not a proof of graph consistency.

Use the [direct CALLS fixture](graph/README.md) for a small closed-world check. The offline localization audit re-scores the historical predictions in the repository. It does not evaluate either new binary.
