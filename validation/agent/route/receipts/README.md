# Offline routing-tag migration trial

[Protocol](../README.md) frozen at 8b84292. New synthetic method migrations on public Go packages, repeated source groups. Six arms in paired randomized order. Real greedy Qwen2.5 Coder 7B inference, 828 responses; no execution of upstream code. Solve requires exact site set **and** the requested tag with typed edits. Menu = all offered sites are required and no omissions (skip reasoning about sites, assume correct tag). Invalid, fallback and tag-only counts and full package bootstrap comparisons including secondary groups in [results](results.json); see also [events](events.json), [panel](panel.json), [digests](meta.json).

## Primary: at least twice as many like-named calls as needed

|arm|visible|menu|exact sites|correct tag|solve / 88|total tokens|site projection solve Δ pp|site projection token saving %|
|---|---:|---:|---:|---:|---:|---:|---:|---:|
|rg|88|0|4|50|2|46173|42.05 [33.72, 52.94]|61.04 [54.94, 64.89]|
|trace|64|3|6|55|4|34874|39.77 [31.97, 49.28]|48.42 [39.45, 55.05]|
|impact|87|54|40|65|30|20428|10.23 [3.12, 18.75]|11.94 [5.02, 19.58]|
|prune|88|15|11|58|9|34159|34.09 [26.42, 43.33]|47.34 [38.41, 52.87]|
|matched|55|49|36|67|29|18042|11.36 [4.76, 18.82]|0.29 [-0.91, 1.60]|
|sites|87|81|49|66|39|17989|—|—|

Bracketed intervals: 95% package percentiles over 23 packages, not independent projects. Total tokens = prompt plus generation, excludes retrieval and compiler costs. Positive savings favor site projection; matched borrows its menu length.

## Secondary solves / tokens

|arm|moderate (26)|simple (24)|pooled (138)|
|---|---:|---:|---:|
|rg|2 / 9023|9 / 5310|13 / 60506|
|trace|2 / 7018|9 / 5164|15 / 47056|
|impact|3 / 6975|8 / 4962|41 / 32365|
|prune|3 / 7918|9 / 5283|21 / 47360|
|matched|2 / 6985|8 / 4958|39 / 29985|
|sites|2 / 6919|8 / 4962|49 / 29870|

## Decision and limits

The primary joint bar passed on this **ambiguity-enriched, synthetic workload**. Even with the requested tag supplied by the user in natural language rather than by a deterministic tool, local site projection led 2.0 trace by 35 solved migrations and saved 48.42% of inference tokens. It also led both lexical policies. Relative to the existing *caller* projection rather than 2.0, the incremental gain is smaller (+9 solves, −11.94% tokens). The length-matched control confirms shortening alone does not explain the solve lift. An ideal menu is common (81/88) but not guaranteed: six fallbacks, and one case without every necessary site visible. Tools alone do not ensure model success. A language-specific refactoring tool with full type information should do much better here.

The solve lift disappears on less ambiguous inputs. The pooled result depends on the deliberately skewed sample; **not** a general savings estimate. In particular this is not issue repair or SWE-bench resolution. Prior [per-client origin trial](../../origin/receipts) had zero solves. These are new method targets, not independent codebases. Rates and intervals are descriptive after multiple studies. Do not equate this with the effect of #225, a reranker, or an end-user product default.

Audited with `score.py --export --check`: rebuilt the enrollment and requests, recomputed retrieval using the same two binary digests (2.0 `f1ae924`, prototype `336702e`), replayed typing and grading, then independently reaggregated the exported events with `score.py` for byte-identical results. Does not replay model sampling. The graph provides path and line, not an edit guarantee. If using the output for edits, check the exact selector and validate the changes.

### Product candidate replay

Also ran `python3 -B score.py --check /absolute/old /absolute/candidate` using the rebuilt Linux x86_64 CLI (`cargo build --offline --locked --release -p sylphx-repomap --bin repomap`, rustc 1.100.1, commit `39b211f79697dfd168e66f373058d040caf42242`, SHA256 `7ac0382629a9ff7209d3d2adecae87697de76faf951ee02652610b8bca7f49b3`). Different candidate binary digest as expected after integration with the Go test command. The retrieval assertions, request digests, edits and typed grades still passed; `cmp` matched the entire results file (SHA256 `c28b80c342fe87dbd11b6cb5dc5612d604febf9b1d542f268d0bc863eccf563b`). Replays the same 828 recorded responses, not an independent trial.
