# Local Go migration trial: better menus, not model reasoning

[Plan and runner at 8d9ea1b](https://github.com/SylphxAI/repomap/tree/8d9ea1b/validation/agent/gochange). 77 cross-file tasks from 29 standard library packages. Three tools with identical syntax filtering. The model was **constant**: ALL on 324/324 requests, including on retries and empty menus. Thus the results measure a real local tool-use loop but **no incremental benefit from the model**. An automated ALL action gets the same solves with zero inference. Where a type checker is available it can compute this exact restricted target set directly. No unit tests, real bug fixes, broad agent claims or measured benefit attributable to #225. The `impact` query entered separately (#226).

|Arm|Ambiguous solves / 50|Total tokens|Simple solves / 27|Total tokens|Pooled solves / 77|Total tokens|
|---|---:|---:|---:|---:|---:|---:|
|rg|0|24,120|27|4,175|27|28,295|
|2.0 trace|10|11,014|18|4,568|28|15,582|
|impact|35|9,889|23|4,019|58|13,908|

**Primary joint target missed.** On the 50 disambiguation problems (21 package clusters), impact vs trace wins/ties/loses 26/23/1. +50 pp solves (95% package-bootstrap interval +33.33 to +66.67) but only 10.21% fewer tokens (interval −39.43 to +42.91), below the 30% target. Vs rg 35/15/0, +70 pp (+52.17 to +86.27) and 59% savings (+48.77 to +67.90). No adjustments for multiple comparisons. The requirement for same-name decoys means rg+ALL **must** fail every primary case. On the simple stratum impact loses four solves vs rg. Do not extrapolate the pooled mix. Totals include all retries and failures; an empty menu costs little but **cannot solve** a task. On primary cases trace returned 16 empty menus vs three for impact, and all required locations were present in 22 vs 42 respectively. No invalid selections or retrieval errors.

## Replay

From `validation/agent/gochange`:

```sh
python3 -B analyze.py | cmp - receipts/results.json
python3 -B audit.py  # needs stated Go toolchain; no model, network or product required
```

`audit.py` re-generated the 365-case sampling frame, 577 source digests as a single hash, the panel, every prompt hash conditional on the retrieved menu, and all 324 compiler verdicts and diagnostic hashes. For a fresh retrieval and inference run, see the parent protocol (frame, model and binary hashes in `meta.json`); the digest of the private raw stream includes machine-specific response IDs and timings. `events.json` contains no source text or diagnostic strings. `analyze.py --export` checks local raw requests before writing these files. Do that in a separate checkout to avoid overwriting this record.
