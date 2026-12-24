# Frozen T-4105: one blind comparison, five methods

**Subject:** [`79e3d485d01267da928432cb82a46fb0fc748350`](https://github.com/SylphxAI/repomap/commit/79e3d485d01267da928432cb82a46fb0fc748350), the first `freeze: T-4105` on `feat/incremental-context`. **Hosted run:** [51515793288, attempt 1](https://github.com/SylphxAI/repomap/actions/runs/51515793288/job/159207678805) at evaluator [`da61e39`](https://github.com/SylphxAI/repomap/commit/da61e391a2e2b1d88fc92a69fdfb76de12aecfdf). [Machine-readable results](receipt/summary.json) · [prediction lock](receipt/locked/lock.json) · [hashes](receipt/SHA256SUMS).

**Frozen live found every required file on 17/36 subjects, versus 14/36 for 2.0.0.** It won five paired cases and lost two. It did worse on multi-file changes (4 vs 5 of 19). It also had the lowest warm p99 on both workloads, but slower initial warmup than 2.0.0, and was neither the lightest nor the most token-efficient method. All five returned the edited path 100/100 times. **Only the frozen method omitted the new identifier from every response.** Its 15.393 ms edit p99 is for returning the path, not demonstrated delivery of the new symbol text.

[Hosted artifact 17741508226](https://github.com/SylphxAI/repomap/actions/runs/51515793288/artifacts/17741508226) (subject to expiry; ZIP SHA-256 `c1641a7f5c00d19eebd6b1da6051db81456be7174ec61099475956e18fbdacdc`) is preserved unpacked in [receipt](receipt). The Actions job recorded the prediction lock `2f0edb4919f604294baacaf0196fdc16c51ea370be9bd0505a05222e367d324b` at 2026-12-24 06:04:11 UTC. I verified the lock and checksums against the job log, reconstructed the 36 cases and stressor, and independently reproduced every aggregate from the locked observations. All 185 warmups and 680 timed requests completed without error. No reruns.

## Localization: 36 change subjects, 24 held-out projects

All@10 requires **every** modified eligible source among the first ten distinct returned relative paths, including the package prefix. Any@10 requires at least one. Counts below except where indicated. W/T/L is always **the candidate's** wins / ties / losses against that row on paired binary All@10, including ties on failures. TS, JS and Python are the target repo language with at least one gold file in that language, not necessarily every gold file. Multi = multiple target files. Components = at least two non-excluded package manifest paths (`package.json`, `pyproject.toml` or `setup.py`) in the target preimage (a proxy, not verified cross-package edits).

| Method | All@10 | Any@10 | TS /29 | JS /1 | Python /6 | Multi /19 | Components /12 | Candidate W/T/L |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| Frozen live | 17/36 (47.2%) | 24 | 12 | 1 | 4 | 4 | 5 | — |
| RepoMap 2.0.0 | 14/36 (38.9%) | 21 | 9 | 0 | 5 | 5 | 5 | 5 / 29 / 2 |
| Aider | 3/36 (8.3%) | 10 | 1 | 0 | 2 | 0 | 2 | 14 / 22 / 0 |
| rg + tree-sitter | 13/36 (36.1%) | 19 | 9 | 1 | 3 | 4 | 4 | 4 / 32 / 0 |
| SCIP | 8/36 (22.2%) | 17 | 6 | 0 | 2 | 1 | 0 | 10 / 25 / 1 |

**Selection:** three sealed pages of 100 GitHub search results. The first 181 in the registered order yielded 24 projects from distinct owners (19 TS, 4 Python, 1 JS), created Dec 23–24 UTC. Exclusions: 147 without a qualifying case, 7 metadata, 2 fetch, 1 repeat owner; 119 not needed. Twelve projects contributed two cases, twelve one. The 36 distinct parent workspaces contained 181–616 eligible files each (median 287.5), with 69 gold files across cases. No exact full repository name or subject appeared in the 795 distinct tracked blobs checked across 55 earlier tips plus the freeze (case insensitive). This cannot rule out mirrors, copied code, untracked data or training exposure. The language imbalance, particularly **one JS target**, precludes broad language conclusions.

Each parent snapshot is assembled with two other projects (one package per language). Distractors may recur; no postimage is used for its own prediction. These are **assembled source-only monorepos**, not organic dependency graphs. Subjects are verbatim, written after implementation. This evaluates localization, not patch correctness. The sample is clustered, small, very recent and filtered; not an estimate for all repositories, languages or future issues.

**Full-answer costs**, after one neutral warmup per engine per case. Times p50 / p99 in ms. Inputs: 478 query tokens per method in total, no buffer.

| Method | Returned | Errors | All returns ms | All@10 hits ms | Output tokens | /return | /All@10 | Peak MiB |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| Frozen live | 36 | 0 | 0.795 / 1.002 | 0.761 / 1.002 | 36,056 | 1,001.6 | 2,120.9 | 44.9 |
| RepoMap 2.0.0 | 36 | 0 | 6.103 / 8.322 | 6.103 / 7.406 | 71,165 | 1,976.8 | 5,083.2 | 98.7 |
| Aider | 36 | 0 | 248.883 / 473.902 | 243.762 / 367.842 | 58,270 | 1,618.6 | 19,423.3 | 229.1 |
| rg + tree-sitter | 36 | 0 | 349.622 / 1,114.661 | 472.754 / 836.116 | 10,209 | 283.6 | 785.3 | 38.8 |
| SCIP | 36 | 0 | 1.064 / 3.071 | 0.877 / 3.071 | 5,304 | 147.3 | 663.0 | 895.8 |

The candidate missed at least one required file on 19 cases (7 partial, 12 with no target). Its net advantage over 2.0.0 came from single-file changes (13 vs 9 of 17); neither exceeded 5/19 on multi-file changes. The candidate used fewer output tokens per complete hit than 2.0.0 or Aider, but more than rg or SCIP. The very short warm SCIP queries exclude substantial indexing time; see setup below.

## Edit to query: 500,000 nonblank TypeScript lines, 100 edits

20 independent packages × 25 files × 1,000 lines; 50,000 generated exported functions in local call chains. One persistent session per method. Each full-buffer replacement renames the last function of the **same file** to a different fresh identifier, with that identifier alone as the query. The candidate receives an in-memory overlay against an unchanged disk base; others receive the corresponding disk write and can invalidate by path. No other files change.

| Method | Changed path@10 /100 | ID in text /100 | Both /100 | Candidate W/T/L on path |
|---|---:|---:|---:|---:|
| Frozen live | 100 | 0 | 0 | — |
| RepoMap 2.0.0 | 100 | 100 | 100 | 0 / 100 / 0 |
| Aider | 100 | 100 | 100 | 0 / 100 / 0 |
| rg + tree-sitter | 100 | 100 | 100 | 0 / 100 / 0 |
| SCIP | 100 | 100 | 100 | 0 / 100 / 0 |

The registered fresh-path hit is a **weak** test: the path is supplied as part of the edit, and is constant. ID checks case-sensitive substring presence anywhere in the full response, not identifier resolution. It favors methods that print symbols or source and could count a query echo. Neither metric proves freshness of an internal graph. In particular, [live context](https://github.com/SylphxAI/repomap/blob/79e3d485d01267da928432cb82a46fb0fc748350/crates/repomap-core/src/index/live.rs#L63-L85) returns location/relationship data, not matching symbol text. Lack of the ID alone does not establish staleness. No extrapolation to multi-file edits, natural refactors or dependency propagation.

**Edit plus full answer**, including synchronous write or serialization, invalidation and any necessary reindex. Times p50 / p99 in ms. Inputs: 1,107 query tokens and 1,004,507 buffer-content tokens per method in total (common payload; disk writes aren't LLM prompts).

| Method | Returned | Errors | All returns ms | Path hits ms | Both hits ms | Output tokens | /return | /path hit | Peak MiB |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| Frozen live | 100 | 0 | 14.137 / 15.393 | 14.137 / 15.393 | — / — | 12,800 | 128.0 | 128.0 | 49.9 |
| RepoMap 2.0.0 | 100 | 0 | 3,180.820 / 3,231.319 | 3,180.820 / 3,231.319 | 3,180.820 / 3,231.319 | 22,887 | 228.9 | 228.9 | 947.1 |
| Aider | 100 | 0 | 5,345.628 / 5,659.027 | 5,345.628 / 5,659.027 | 5,345.628 / 5,659.027 | 170,807 | 1,708.1 | 1,708.1 | 260.6 |
| rg + tree-sitter | 100 | 0 | 16.188 / 17.689 | 16.188 / 17.689 | 16.188 / 17.689 | 2,707 | 27.1 | 27.1 | 29.5 |
| SCIP | 100 | 0 | 3,219.060 / 3,276.264 | 3,219.060 / 3,276.264 | 3,219.060 / 3,276.264 | 1,935 | 19.4 | 19.4 | 364.2 |

Every method ranked the changed file **first** on all 100 edits. All 100 candidate responses had distinct digests, but zero contained the fresh ID, so there is no candidate latency for the stricter path-plus-ID condition. The other four methods met both conditions every time. The frozen path-hit p99 was 2.296 ms below rg on this runner, with more output tokens and higher sampled peak RSS. The candidate returned ten paths per edit versus one for rg, SCIP and 2.0.0 and two for Aider. These are warm, same-file results, not cold times: the candidate took 6.505 seconds on the initial scale warmup versus 3.297 seconds for 2.0.0.

## What the numbers include

- **RepoMap:** stdio MCP `context`, `limit:10`, `format:json`, normal pinned potion-code-16M-v2 model mounted for both, `REPOMAP_EMBED=1`. Frozen live uses `live:true` and, on edits, `buffer:{path,source}`. Paths from `hits[].file` vs `targets[].anchor.path` for [released v2.0.0](https://github.com/SylphxAI/repomap/releases/tag/v2.0.0). I checked the v2 binary hash against the executable extracted directly from release asset `930881205` (`repomap-linux-x64-gnu.tar.gz`), not a rebuild. No search fallback, reranking or extra calls. Not measuring embedding utilization.
- **[Aider](aider_map.py):** upstream aider-chat 0.86.2 `RepoMap.get_repo_map`, native mentions, 1,600-token map budget, no expansion or LLM, file headers in displayed order (not a ranked retrieval list). Invalidate tag, tree and map caches on edits. The first ten distinct displayed file headers are not necessarily the ten highest-ranked files.
- **[rg + tree-sitter](lexical.py):** real ripgrep literal term scan, definition captures, lexical ranking; return up to ten evidence lines. **[SCIP](scip_index.py):** Sourcegraph scip-typescript 0.6.2 and scip-python 0.6.8, offline synthetic project configs, symbol occurrence ranking; return up to ten symbol records. Reindex the affected independent 25k-line package for edits. These two explicit retrieval adapters aren't vendor search products. Project dependencies were not installed.
- **Tokens:** cl100k_base on the entire returned text (MCP tool text, map or adapter evidence), not just scored paths. `/return` = output total / responses; `/All@10` and `/path hit` charge all returns including misses per success. — = not applicable or no observations. Input text counted separately, excluding path and framing. Different answers provide different detail; small outputs need not be better.
- **Time:** [worker](session.py) monotonic wall time from the parsed harness request through a complete answer including MCP round trip and extraction, not container setup, harness transport or external scoring. [Coordinator](run.py) records first result only. Serial execution on one host, engine order rotated by group. Nearest rank: localization p99 is the maximum; p99 of 100 returns is the second slowest. Conditional hit times use different subsets. A timed answer has a 120 s coordinator deadline (600 s for warmup); a terminated session loses remaining edits too. Errors count as misses but have no invented latency or token cost. Fast misses are included in all returns.
- **Memory:** maximum sampled sum of resident pages across the whole container (including Python worker, helpers, indexing and warmup), MiB = bytes / 2²⁰. Linux `/proc/<pid>/statm` on cgroup members at ~10 ms intervals, not allocator or unique memory. Shared pages may count twice; short peaks may be missed.

### Setup costs, separate from timed answers

Initialization measures adapter load or MCP start and handshake inside the worker. Lazy ingestion can occur during the neutral warmup. These times don't include starting Docker or Python itself. Localization: p50 / p99 ms over 36 sessions. Scale: **one** observation per method, shown in both columns of each pair. Failed warmups counted separately.

| Localization | Init ms | Warmup ms | Failed warmups |
|---|---:|---:|---:|
| Frozen live | 2.325 / 2.456 | 1,181.861 / 2,557.463 | 0 |
| RepoMap 2.0.0 | 2.429 / 2.641 | 554.082 / 1,154.107 | 0 |
| Aider | 417.271 / 445.182 | 4,134.446 / 9,261.715 | 0 |
| rg + tree-sitter | 48.491 / 52.900 | 210.129 / 461.932 | 0 |
| SCIP | 31.265 / 33.199 | 26,215.258 / 55,704.842 | 0 |

| 500k lines | Init ms | Warmup ms | Failed warmups |
|---|---:|---:|---:|
| Frozen live | 2.311 / 2.311 | 6,504.998 / 6,504.998 | 0 |
| RepoMap 2.0.0 | 2.381 / 2.381 | 3,296.905 / 3,296.905 | 0 |
| Aider | 419.039 / 419.039 | 49,220.475 / 49,220.475 | 0 |
| rg + tree-sitter | 48.079 / 48.079 | 9.993 / 9.993 | 0 |
| SCIP | 31.652 / 31.652 | 63,784.519 / 63,784.519 | 0 |

## Evidence and reproduction

This panel is **retired**, not a new dev or blind test. No result-based substitutions. All links below concern the validation branch, not main or release builds.

1. [Protocol](PROTOCOL.md) registered [before selection](https://github.com/SylphxAI/repomap/commit/065108920a5d6d1c9a2e857859a8d4086ef3d994); [seal](seal.json) and authenticated encrypted source escrow [before freeze](https://github.com/SylphxAI/repomap/commit/90598248aff0e4f02251f25225f1426907ce884c). Registered [scorer and guard](https://github.com/SylphxAI/repomap/commit/d218b89b966bf6f37a3ac8a1d739803d3aa10bce). [Only subsequent changes for the run](https://github.com/SylphxAI/repomap/compare/d218b89b966bf6f37a3ac8a1d739803d3aa10bce...da61e391a2e2b1d88fc92a69fdfb76de12aecfdf): bind first freeze; explicitly request JSON for it too, as in its MCP test.
   Server-side timeline (2026-12-24 UTC, Actions run creation, not Git author dates): [seal smoke](https://github.com/SylphxAI/repomap/actions/runs/51511170965) 04:41:17 → [coordinator smoke](https://github.com/SylphxAI/repomap/actions/runs/51511418534) 04:43:03 → [scorer push](https://github.com/SylphxAI/repomap/actions/runs/51512167081) 04:48:21 (evaluation gate skipped) → [candidate CI](https://github.com/SylphxAI/repomap/actions/runs/51513470685) 04:57:46 → [one evaluation](https://github.com/SylphxAI/repomap/actions/runs/51515793288) 05:13:39. The independent adapters are byte-identical to their registration. The validation and candidate branches share a base, not engine changes.
2. [Workflow](../.github/workflows/trial.yml) on hosted Ubuntu 24.04; [runner, container and dependency versions](receipt/environment.txt), [npm lock](receipt/package-lock.json), [model, binary, Cargo.lock and evaluator hashes](receipt/binaries-and-source.sha256). The coordinator verified the seal and projections and checked candidate-tree overlap. Placement and distractor choice follow the sealed seed; for distractors use their oldest included parents. Inference containers had no network, history, dependency installs from the corpus, secrets, gold, seeds or target diffs. They saw a clean preimage and successive current inputs only. The coordinator wrote the prediction digest **before** disclosing the manifest and scoring.
3. [Post-lock manifest](receipt/locked/manifest.json) contains public Git pins, subjects, gold, source hashes and synthetic recipe inputs. [Observations](receipt/locked/results.jsonl) contain session timestamps, warmup, sample count, peak bytes, ordered path lists, timings in ns, errors, byte/token counts, identifier containment and SHA-256 of whole response text, not the snippets. [Query/overlay tokens](receipt/locked/inputs.json) are separate. Rescoring and re-aggregation work offline. Auditing exact response bytes or recounting output tokens from scratch would require inference and would be subject to nondeterminism.

From the validation checkout, repository root, CPython 3.12 without `-O`:

```sh
echo '09cfda27aa9b75b05db173524ff697ce4c0b11212189b7861a36c16d9625314b  trial/receipt/SHA256SUMS' | sha256sum -c -
(cd trial/receipt && sha256sum -c SHA256SUMS)
python3 -B trial/score.py trial/receipt/locked | cmp - trial/receipt/summary.json
python3 -B trial/audit.py trial/receipt
```

Use the commit-pinned copy or compare the root checksum with the independent Actions job log. These are hash checks, not a signature. The last command checks the seals and session structure and independently recalculates the entire summary. Optional audit flags (can be combined): `--inputs` regenerates the 500k lines, checks fresh identifiers and recounts request tokens (needs tiktoken 0.12.0 and cl100k_base cache or network); `--overlap` rechecks full-name/subject matches against the 55 prior tip objects plus the frozen tree (needs those Git objects); `--sources` fetches public Git objects at pinned SHAs into temporary bare stores to verify parent, subject, changed paths, projections and exact schedule. No checkout or execution of corpus code. Public availability of the pins is not guaranteed indefinitely.

**Inference reproduction only, on a fresh disposable hosted CI runner**, not a replacement score. Use evaluator `da61e391a2e2b1d88fc92a69fdfb76de12aecfdf`, with the published manifest copied to `$RUNNER_TEMP/manifest.json` and the candidate checked out separately at `frozen/`, credentials not persisted. Match [hosted build](../.github/workflows/trial.yml) and recorded environment. No secret, encrypted panel access or `evaluate:` push needed. Example after checkout and toolchain setup:

```sh
set -euo pipefail
export CANDIDATE=79e3d485d01267da928432cb82a46fb0fc748350
test "$(git rev-parse HEAD)" = da61e391a2e2b1d88fc92a69fdfb76de12aecfdf
test "$(git -C frozen rev-parse HEAD)" = "$CANDIDATE"
echo "891d3f679ccd88fff8184b21945adf8c53d8d9bee70927077126415b19638419  $RUNNER_TEMP/manifest.json" | sha256sum -c -
(cd frozen && cargo build --release --locked -p sylphx-repomap)
cp frozen/target/release/repomap candidate
bash trial/prepare.sh
.venv/bin/python -B trial/run.py --replay "$RUNNER_TEMP/manifest.json" replay
python3 -B trial/score.py replay
```

The manifest and harness fix the workloads, not the CPU, cache state, all toolchain/container tags or ranking ties. Compare versions and hashes, not just package names. A reproduction is not another blind sample.
