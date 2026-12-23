# RepoMap 2.0.0 measurement receipts

Run `python3 -B bench/release-2.0/replay.py` from the checkout with Python 3.9 or newer. No network, model, binary or third-party dependencies are needed. This recomputes results from saved observations. It does not run new searches or model trials.

[Methods, timing limits and interpretation](https://sylphxai.github.io/repomap/benchmarks) · [PR #222 including pins, uncertainty and the case ledger](https://github.com/SylphxAI/repomap/pull/222)

## Reading the records

- [Verified replay](https://github.com/SylphxAI/repomap/actions/runs/51440667035) produced `verified.jsonl`. Join by ID to the [500-item manifest](../localization/manifest.json). Use gold paths in lexicographic order. The replay added instrumentation to retain returned spans. Its engine source matched the release head `640456a`. The complete input localization JSON had SHA-256 `675be88b6412ff6d04e2e72f3fcaad57a567bcbbc2af89ba70a64252824458dd`.
- `study-d.jsonl` gives the 120 first predictions as scoring inputs. Each row has the published case ID, cohort and one array of inclusive old-side intervals per gold path. Empty arrays represent insertion-only paths. The manifest SHA-256 was `3a0ab4cd34b52a0d05616cba96ec8284801ba71bd9ef74e92007101449c85b7e`. The panel is retired.
- In both files, `repomap` denotes 2.0.0, `prior` is 1.11.0 and `spanner` is SpannerCG MCP. For each method, `ranks` gives the one-based first distinct-file rank of each gold path among up to 100 results, or null for a miss. `hits` retains every gold-path occurrence in the first ten raw results as `[raw rank, zero-based gold path index, first line, last line]`. Omitted non-gold paths still occupy their original ranks. These projections allow checking scores without exposing task text or requiring third-party checkouts.
- `timing.jsonl` records the 96 matched macOS sessions in execution order. Each includes the first response, three target durations, four direct RSS readings and any paired CLI restarts.
- `search.jsonl` retains paired repository scores and revisions from [the release search comparison](https://github.com/SylphxAI/repomap/actions/runs/51439084566). The panel named `semble` is the public question set. Both score columns are RepoMap versions.
- `runtime.jsonl` contains five Linux runs. The run number identifies a [GitHub Actions run](https://github.com/SylphxAI/repomap/actions). The last run is the release head. `cold_ms` starts with the first launch. `uss_bytes` has one entry per process. Each shared throughput pair contains four ordered v1 samples and the matching candidate samples. `scale` contains 36 elapsed milliseconds.
- `impact.jsonl` covers 96 [paired CLI and MCP checks](https://github.com/SylphxAI/repomap/actions/runs/51439170825). The equality flag records whether decoded outputs matched.
- `agents.jsonl` contains two six-task Python slices in each condition on build `b93db2acc5da`. The primary JSON presentation is `final`. The later text repeat is `control`. Both use the same tasks. Tokens include prompt and generated tokens across all calls, including failures. Lookups include one automatic entry per task.
