# Locked Verified replication of the D+ caller

Freeze before dispatch. Not a blind benchmark: the public Verified aggregate
has been used for reporting including an earlier (rejected) path ranker. This
is one confirmation of the frozen, independently selected read planner. No
ranking changes. No change based on either Verified or retired panel feedback.

* One `bench.yml` manual CI experiment (retry infrastructure failures only).
  Build only the merged product bf30095195bae336dd903906f4d25e7a92a44010
  once with locked release dependencies. Use the same `localize.py` selection,
  pinned dataset revision, base checkouts, hybrid cold index check, MCP warmup,
  20k-character query bound, JSON limit 100 as 2.0. All 500 tasks, 25 shards;
  guard manifest and model hashes. No row outputs or raw errors. No filtering,
  no interim or shard-level analysis, no fitting; no benchmarks locally.
* Use a **shared** search result; call `compare.revise` as frozen on 13659b8
  with identity path IDs, model from 51567104721. Input to planner: original
  query, hits, and files read from base at first ten raw slots. Output must keep
  all paths in order, keep the tail after ten unchanged and cost at most the
  original inclusive line sum at ten for **each** issue, charging duplicates.
  Report totals and planner ms p50/p95 including local reads (excluding load,
  shared retrieval and harness path validation). Not a token or latency win.
* Primary: **any** exact interval in first ten raw slots; report counts,
  paired W/T/L and two-sided exact sign test on discordant pairs (descriptive,
  not independent due to repository clustering). Look for net improvement
  without lower any-overlap. Also report any-overlap, complete coverage of
  **all** intervals under exact and overlap respectively; repeat on all 71
  multi-file tasks. Use exact repo-relative file paths. Use pinned manifest
  ranges as-is (including insertion anchors, unlike D+); compare single
  intervals, no stitching. Require agreement with release scorer on shared
  metrics. Include All@10 (all target paths at ten distinct files), by
  construction unchanged. No combining D+ and Verified or claiming transfer
  to agent solve rate. Publish negative as well as positive outcomes.
