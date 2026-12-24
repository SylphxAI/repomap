# Checking the ordinary map path for regressions

Compare **two release binaries** on the same idle Linux host, with Python
3.9+ and readable `/proc/<child>/maps` and `smaps_rollup`. This exercises
normal indexing and `map`, not `impact --oracle`. Build the pre-change tree
(`f1ae924b00324149ce53b9a07256b5a65618d17b`) and candidate with the same
Rust toolchain, target, features and flags. Keep the baseline outside Cargo's
target directory. From the repository root:

```sh
# In the clean pre-change checkout:
cargo build --locked --release
cp target/release/repomap /tmp/repomap-base

# In the candidate checkout:
cargo build --locked --release
python3 -B bench/oracle/baseline.py /tmp/repomap-base target/release/repomap \
    --pairs 7 --files 2048 > /tmp/repomap-paired.json
jq .summary /tmp/repomap-paired.json
```

For a plumbing check only, use `/tmp/repomap-base` for both paths and
`--pairs 1 --files 32`. Do not draw performance conclusions from a smoke run.

## What the numbers mean

The default synthetic checkout contains 64 TypeScript packages, each with
31 pricing pipelines of 12 documented functions and a test file. Imports
connect plans within and across packages; tests call six plans each. Both
builds read the same files. The report includes SHA-256 digests of the binaries
and corpus (relative path, NUL, contents, NUL in generation order). Each pair
runs both builds in succession, reversing order on alternate pairs. Each arm
gets new cache and publication directories. Embeddings are off, Rayon uses
two threads per process, and inherited `REPOMAP_*` settings are cleared.

- `publish_ms`: separate fresh-cache `index --snapshot … --json` wall time,
  including process startup, publication and JSON decoding. `snapshot_bytes`
  is the length of the returned `.rmb` file, counted once, not the cache
  directory size or allocated filesystem blocks.
- `cold_map_ms`: start a fresh stdio MCP worker with **another empty cache**
  and **no mount**. Time from before launch through initialization and
  decoding the first `tools/call` response for `map` in JSON format. Parsing
  the inner map and closing the worker are outside the timer.
- `mounted_map_ms`: median of four fresh workers' first-map latencies with
  the same timer. All four use `REPOMAP_BASE` pointing to this arm's snapshot
  and reuse the publisher's verification receipts. Launch them sequentially
  to avoid measuring contention, keeping all alive after their replies.
- `fleet_pss_kib`: sum of `Pss:` in the four workers' `smaps_rollup` after
  their maps. Shared pages count proportionally, unlike summed RSS. This is
  whole-process resident memory, not peak memory or just the mapped file.
  The controller, cold worker and publisher are excluded. Missing PSS, a
  missing snapshot mapping, unexpected parse/cache counts, or graph-count
  drift invalidate the run.

`summary` reports both absolute medians and the **median of within-pair
candidate/base ratios**, not a ratio of medians. Lower is better for every
metric. `no_increase` is true at or below 1.0, with no hidden tolerance.
The top-level flag requires all five metrics to meet that threshold.
Exit success means a complete measurement, not a pass. Inspect the raw
`pairs` and repeat on quiet hardware if timings vary; never discard slow
pairs selectively. Cold refers to process and application cache, not a
flushed OS page cache. This does not measure transfer validation, concurrent
throughput, or search quality.
