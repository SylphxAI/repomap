---
title: RepoMap 2.0.0 benchmarks
description: Paired measurements of shared memory, startup, retrieval and agent edits. Includes the Study D blind comparison, timings and replayable data.
---

# RepoMap 2.0.0 benchmarks

**The biggest change is what happens when the next agent starts.** With a prepared snapshot, 64 Django processes used 888 MiB of private memory in total, down from 8,643 MiB. One local CLI query took 19 ms after export. Moving that snapshot to a new consumer still incurs a validation cost.

The [2.0.0 release](https://github.com/SylphxAI/repomap/releases/tag/v2.0.0) and the [tested PR head](https://github.com/SylphxAI/repomap/commit/640456ae99d870caa9fe33f0053ededdbc058df1) have identical source trees. The comparisons below use 1.11.0 as the baseline. We identify earlier builds separately.

[Recompute the tables](#reproduce) · [Fresh blind results](#study-d) · [Agent editing](#agent-editing) · [September 2026 archive](/benchmarks-september-2026)

## Shared memory and launch time {#systems}

[Linux release run](https://github.com/SylphxAI/repomap/actions/runs/51439084566) on a GitHub-hosted x86-64 runner, four CPUs. The [snapshot guide](/guide/snapshots) explains how to reproduce the setup.

| Django workload | 1.11.0 | 2.0.0 mounted |
|---|---:|---:|
| Index preparation | 2.67 s | 3.67 s |
| First local CLI query after preparation | 374.32 ms | **19.02 ms** |
| Next 11 CLI queries, median | 371.46 ms | **20.91 ms** |
| 60 warm MCP queries, median | 1.906 ms | **1.436 ms** |
| 64 processes, total private memory | 8,643 MiB | **888 MiB** |

**89.7% less private memory** refers to the sum of unique resident memory after queries. It excludes shared pages. Total system RAM, disk usage and the RSS of an individual process answer different questions.

**19.7× faster first local query** compares fresh CLI processes with the OS page cache available. Local publication pays for validation up front. Without a mount, 2.0 took 555 ms on first launch. Three fresh consumer launches took 135.86, 126.31 and 130.20 ms. A 25 ms cold start is not established for a transferred snapshot.

### Throughput and scale

With eight clients on a shared Unix socket, median paired queries per second rose **69.7% on Django** and **87.2% on rust-analyzer**. We paired each of four turns with its v1 control before taking the median ratio. The socket shares a live checkout. The private memory experiment used separate processes.

The 500,000-file synthetic index held one function per generated Python file. The build took 14.45 s. On 36 identifier, word and description queries the median was **4.04 ms**, maximum **4.57 ms**. The files had no call edges. Results on a densely connected monorepo can differ.

| Earlier paired runs | First local query, v1 → mounted | 64 processes, MiB | Shared QPS gain, Django / rust-analyzer | 500k median / max, ms |
|---|---:|---:|---:|---:|
| [Round 3](https://github.com/SylphxAI/repomap/actions/runs/51422500702) | 367 → 19 ms | 8,638 → 845 | 35.1% / 41.6% | 4.07 / 4.60 |
| [Round 3 repeat](https://github.com/SylphxAI/repomap/actions/runs/51422518933) | 369 → 19 ms | 8,640 → 851 | 34.0% / 39.9% | 4.17 / 4.76 |
| [Round 4](https://github.com/SylphxAI/repomap/actions/runs/51436823631) | 298 → 16 ms | 8,647 → 875 | 70.0% / 91.1% | 3.11 / 3.78 |
| [Round 4 repeat](https://github.com/SylphxAI/repomap/actions/runs/51436806880) | 386 → 19 ms | 8,645 → 873 | 69.9% / 89.7% | 4.26 / 5.71 |

Across both earlier Round 4 runs and the release head, **106/108** queries finished under 5 ms. The release-head warm median exceeded the 1.3 ms goal.

### Structural verification

[Two Linux trials](https://github.com/SylphxAI/repomap/actions/runs/51439170825) alternated a broken and a compatible call on 512- and 4,096-file fixtures. Each trial made 24 edits per size. The CLI and MCP each responded to all 96 edits. **192/192 responses** agreed with the expected diagnostic and test path and took under 50 ms, with a maximum of 34.48 ms. These were repeated fixed-arity checks. They do not measure arbitrary builds or test suites.

## SWE-bench Verified {#file-localization}

[Release replay](https://github.com/SylphxAI/repomap/actions/runs/51440667035) · [Per-issue results](https://github.com/SylphxAI/repomap/blob/main/bench/release-2.0/verified.jsonl)

For each of 500 issues, each engine searched the issue text once at the base commit. Acc@k requires **all** gold fix files among the first k distinct paths, preserving first appearance in up to 100 results. Overlap and exact require at least one matching range among ten raw results. Each path must match. Exact requires both endpoints to match the stored old-side interval. For pure insertions the Verified manifest anchors a neighboring line. Study D below uses only removed or replaced rows. Finding a declaration is different from predicting the precise patch.

| Engine | Acc@1 | Acc@5 | Acc@10 | Overlap /500 | Exact /500 |
|---|---:|---:|---:|---:|---:|
| RepoMap 2.0.0 | 53.6% | 80.6% | **87.4%** | 279 | 28 |
| RepoMap 1.11.0 | 48.8% | 76.2% | 84.6% | 249 | 0 |
| Semble | 34.6% | 63.0% | 72.4% | 114 | 0 |

RepoMap found all files for **437/500** issues, with 16 wins and two losses against v1. Limiting the search to ten raw hits before deduplication gives **435/500**. The 249 v1 overlaps are the paired control here. An earlier measurement reported 262. Long-report query latency regressed from 28.3 to 30.2 ms at the median and from 50.5 to 52.7 ms at p95.

Verified is a historical retrieval suite. We used [300 separate reports](https://github.com/SylphxAI/repomap/actions/runs/51436819592) for development. Repositories can overlap. No patches were generated, compiled or submitted for a SWE-bench resolve score.

### Historical Study C

On 120 earlier change subjects, first-file hits held at 63. All-found improved from 80 to 81, multi-file from 36 to 37 of 72, overlap from 57 to 65 and exact intervals from zero to three. SpannerCG MCP matched seven exact intervals. Only three exact matches existed even in RepoMap’s first 100 hits. Improvement here requires generating better candidate spans. Project-level overlap fell in three Study C projects and two Verified projects.

## Blind localization on new projects {#study-d}

Study D used **120 commit subjects from 24 public repositories in 13 languages**. The three groups each contained eight projects with two single-file and three multi-file changes per project. The selection excluded 586 previous names and 307 repository IDs. The curator saw labels. The engines saw only a clean, shallow parent checkout and the subject. The panel was evaluated once with the frozen binary. It is now retired.

| Engine | Top 1 | All@5 | All@10 | Multi@10 | Line@10 | Exact@10 | NDCG@10 |
|---|---:|---:|---:|---:|---:|---:|---:|
| RepoMap 2.0.0 | 64 | 61 | 74 | 38 | **56** | 3 | 0.6333 |
| RepoMap 1.11.0 | 64 | 62 | 71 | 36 | 52 | 0 | 0.6245 |
| Semble 0.9.2 | **69** | **62** | **78** | **40** | 49 | 0 | **0.6372** |
| SpannerCG MCP 0.1.19 | 31 | 39 | 56 | 32 | 13 | **8** | 0.4007 |

Top 1 credits any required file. All and Multi require all files among distinct paths. Multi uses **72** tasks. The other counts use **120**. NDCG rewards ranking required files earlier. Line and Exact score the first ten raw hits, including duplicates. Eleven insertion-only tasks count as misses. Each fresh MCP session received one neutral request and three identical target requests. Only the first prediction counted. All 480 responses were retained.

| RepoMap 2.0.0 vs 1.11.0 | Wins | Ties | Losses | Difference, percentage points (95% interval) |
|---|---:|---:|---:|---:|
| Top 1 | 0 | 120 | 0 | 0 (0 to 0) |
| All@10 | 3 | 117 | 0 | +2.50 (0 to +6.67) |
| Multi@10 | 2 | 70 | 0 | +2.78 (0 to +6.94) |
| Line@10 | 7 | 110 | 3 | +3.33 (−1.67 to +8.33) |
| Exact@10 | 3 | 117 | 0 | +2.50 (0 to +6.67) |

**What the scores miss.** Longer ranges can overlap more lines. Median / p95 widths among the top ten were 17 / 215 lines for 2.0, 17 / 93 for v1, 18 / 34 for Semble and 1 / 1 for SpannerCG’s SQLite MCP adapter. Eight Semble locations extended beyond the file, two in the first ten. We preserved them. All 11,887 RepoMap 2.0 locations were in bounds. Commit subjects can reveal a solution. Public model exposure is unknown. This sample cannot establish a universal winner.

The [paired results and case ledger](https://github.com/SylphxAI/repomap/pull/222) include all cohorts, pins and comparator differences. Exploratory intervals resample repositories within cohorts 10,000 times using seed 20261223 without multiple-testing correction.

### Matched macOS timing

One preselected case per repository, four methods in rotating order, 96 fresh sessions. Times are medians across cases. Startup includes process creation, indexing and a neutral query. Warm is the median of three 100-hit target requests per session. Direct process RSS includes shared pages. OS cache and host load were uncontrolled.

| Engine | Startup | Warm | RSS |
|---|---:|---:|---:|
| RepoMap 2.0.0 | 362 ms | 3.61 ms | 59.51 MiB |
| RepoMap 1.11.0 | 294 ms | 2.55 ms | 55.26 MiB |
| Semble | 6,363 ms | 44.11 ms | 261.33 MiB |
| SpannerCG MCP | 2,716 ms | 19.63 ms | 300.94 MiB |

On these cases v1 was faster and used less memory. CLI restarts with prepared local caches took 145.23 ms vs 129.78 ms for v1, alternating version order with two launches each. This experiment used separate application caches without the Linux snapshot mount.

## Search quality

The [release search suite](https://github.com/SylphxAI/repomap/actions/runs/51439084566) recorded **zero NDCG@10 losses across 67 repository comparisons** against v1 at four decimal places. This metric rewards relevant files near the top. Average each language’s repositories first, then weight languages equally.

| Panel | 1.11.0 | 2.0.0 | Wins / ties / losses |
|---|---:|---:|---:|
| 63 public repositories | 0.86868 | 0.86953 | 1 / 62 / 0 |
| 4 large repositories | 0.87500 | 0.88060 | 3 / 1 / 0 |

VS Code scored 0.7520, versus 0.7385 for v1 and 0.7392 for Semble on this panel. Individual queries can regress even if a repository average holds.

## Agent editing

Qwen2.5-Coder-7B-Instruct, greedy four-bit MLX, attempted 12 named two-file changes across two Python source slices. The agent had three model calls of up to 450 generated tokens each. We counted the initial lookup, repeated inputs, outputs and failures. Solved means the patch satisfied the task oracle and regression checks within budget. The primary run used the [earlier frozen build](https://github.com/SylphxAI/repomap/commit/b93db2acc5da). It presented definitions as JSON.

| Arm | Lookups | Calls | Tokens | First patch passed | Solved |
|---|---:|---:|---:|---:|---:|
| rg/cat | 19 | 31 | 29,484 | 2 | 3 |
| RepoMap 1.11.0 | 22 | 28 | 18,009 | 4 | 4 |
| 2.0 candidate, primary JSON | 29 | 30 | 15,527 | 3 | 3 |
| Same candidate, text repeat | 20 | 24 | 12,365 | 6 | 7 |

The primary run saved 47.3% of tokens vs rg/cat but solved one fewer task than v1. After observing failures, we restored the earlier text presentation and follow-up behavior. That repeat saved **58.1% of tokens** and **22.6% of model calls** vs rg/cat, with one extra lookup. Repeating the same 12 tasks cannot establish a general success-rate improvement. [Per-task outcomes](https://github.com/SylphxAI/repomap/blob/main/bench/release-2.0/agents.jsonl)

## Reproduce

From a checkout of the [repository](https://github.com/SylphxAI/repomap), run the following with Python 3.9+ to recompute the headline tables without contacting a service.

```sh
python3 -B bench/release-2.0/replay.py
```

[Data layout and scope](https://github.com/SylphxAI/repomap/tree/main/bench/release-2.0) · [Pinned Verified inputs](https://github.com/SylphxAI/repomap/blob/main/bench/localization/manifest.json) · [PR receipts and limitations](https://github.com/SylphxAI/repomap/pull/222)

This recalculates recorded observations. To collect new measurements, use the [benchmark workflows](https://github.com/SylphxAI/repomap/actions/workflows/bench.yml) and document hardware, source revision and cache state. A new blind comparison requires new repositories.
