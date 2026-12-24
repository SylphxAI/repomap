# Estimator repairs – prospective protocol

This companion to [service repairs](README.md) uses the same server, binaries, seed schedule and two-turn approach. Four fresh synthetic Python estimator modules include request validation, three pricing or eligibility functions, report construction and batch processing. Each function has one faulty return. Use all 12 tickets on the same unmodified source, rotating API-name, symptom and report-key cues across roles. No files or function names supplied as metadata to the model. Each ticket stands alone. No third-party code or tasks as inputs.

1. One model query per ticket, extract alphanumeric/underscore terms for every engine. Rotate branch order. No retries, rewrites, embeddings or iterative edits. Model receives retrieved source with paths, original query turn and ticket. No arm labels or scores.
2. `rg`: case-insensitive fixed-string OR search of Python source, two best matching files by distinct terms then path; read whole modules. `windows`: same matches/rank, merge overlapping or adjacent ±4-line windows around **all** hits within those modules. These represent whole-file and focused conventional reads. `prior` and `candidate`: identical search (12 hits), first four distinct symbol extents in rank order, read directly from disk. No fallback for missing symbols. This compares workflows, not matched context budgets or pure search engines. Old control is the supplied 2.0.0 executable built at f1ae924 (no Rust/Cargo changes vs v2.0.0); candidate at 3a07d1c.
3. Score all attempts, including empty retrieval and malformed responses. Require full target def in a returned span, exact path and function, and a single replacement expression passing type and value checks over 39² input pairs. Use the existing bounded AST interpreter, never execute source or generated output. Solve = this constrained repair, not an applied patch or passing a real suite.
4. Report pass and full-definition retrieval counts, charged input, output and total usage across all tickets. Reduction = 1 − candidate / control aggregate. Charge query to every branch; physical usage counts it once. Flag missing usage instead of estimating. Small related synthetic cases, one local model/seed schedule, no statistical or generality claims. Inspect misses alongside cost: missing context can look cheap.

From `validation/agent`, with setup per README and idle server, run `python3 -u estimators.py .local/estimators` and `python3 estimators.py .local/estimators --summary`. `MODEL_FILE` may point to the served GGUF for hashing. Use a fresh directory or resume only after the previous writer exits. Keep raw.jsonl and manifest.json regardless of outcome.

## Observed results

Protocol pushed as `8dbd2fc` before model calls. All 48 attempts retained. Replay the summary via `python3 estimators.py estimator-receipts --summary`. The manifest identifies the original runner: its final summary raised a TypeError adding nested cache metadata **after** all verdicts were persisted. Only the summary aggregation was corrected; no reruns. The 60 HTTP calls reported 16,546 input and 828 output tokens (17,374 total), none missing.

| Workflow | Full definition | Passed | Input | Output | Total |
|---|---:|---:|---:|---:|---:|
| rg whole reads | 8/12 | 1/12 | 5858 | 260 | 6118 |
| rg windows | 8/12 | 1/12 | 4113 | 262 | 4375 |
| prior symbols | 10/12 | 1/12 | 4555 | 258 | 4813 |
| candidate symbols | 10/12 | 1/12 | 4555 | 258 | 4813 |

Candidate used 22.2% fewer input tokens (21.3% fewer total) than whole reads, but 10.7% **more** input (10.0% more total) than windows. Both RepoMap builds produced identical repair prompts and answers, passing ticket 2 only; both rg workflows passed ticket 4 only. No solve-rate gain or candidate-specific saving. The two additional retrieved definitions did not produce passing fixes. All four modules are 55 lines and share structure. Underscore identifiers remain intact for fixed-string rg; invented compound identifiers can miss even if individual words occur. No inference about more flexible grep agents, unrestricted editing, or graph improvements.
