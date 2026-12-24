# Study D+ — single-use holdout, registered before collection

Frozen baseline f1ae924b00324149ce53b9a07256b5a65618d17b vs
3a07d1cc9998318fe45db3f47f40586594bd0499, respectively SHA256 binaries
`7189017e44367d820476db78a8b59beec3e3fc9a7ebd42bcdb66675754101ea9` and
`119534914e37fa6dcdae78d71cf33ab43495d8e9080590d1cf788b4e3fcbcf0a`.
No tuning, interim scores, label inspection by developers or score-driven
replacements. The prior D ledger contributes exclusion IDs only. No SWE tasks.

## Frame

At 02:12 UTC Dec 24, 2026 only five public post-Dec-23 repositories matched
size 300–8000 KiB with >1 star, too few for a mature 24-project panel.
Instead query public nonfork nonarchived GitHub repos created Dec 1–22,
2026 with >=4 stars and size 300–5000 KiB, first page by stars per GitHub
primary language. Freeze returned metadata privately. Exclude prior D names,
any names found in tracked project/dev/benchmark material, and obvious mirrors,
benchmark suites or repomap projects. Fresh to this comparison by identity,
not proof against copies, prior human exposure or model training overlap.

Take 24 successes round-robin by language, one owner once, in fixed order
Python, Rust, Go, TypeScript, Java, Swift, Kotlin, C++, C#, JavaScript, PHP,
Ruby, C, Dart, Scala, Lua. Within language descending stars, tie by full name.
Skip unavailable/ineligible entries (up to 12 per language); require >=13
languages. Assign successive blocks of eight to A/B/C (administrative strata).
Use recent default-branch first-parent history (up to 60), single-parent commits
only, distinct informative subjects (no test/docs/dependency/merge/boilerplate
subjects), Dec 2026 through Dec 23 UTC. Query = subject verbatim. Gold = all
modified existing regular source files outside tests, generated and vendored
areas (1–5); additions/deletions and non-source files aren't targets. Use old
line ranges of zero-context diff hunks, no credit for pure insertions. First
two qualifying single and three multi per repo. No search-based eligibility.
Use regular source-only parent trees, no checkout, hooks, configs, symlinks,
submodules, or execution. Publish manifest SHA256 before either engine runs.
Keep repository/commit pins and subject digests under custodian seal for replay;
record opaque file IDs, not third-party source, subjects, snippets or paths.

## Comparison

Independent fresh MCP process/cache per case and arm, alternate arm order by
case, local hybrid model, neutral search `initialize application` then three
target calls (limit 100 JSON without content). Trial one only for scoring;
operational failures count as misses, no retries. `score.py` frozen at 811b85d:
primary All@10 (distinct files), key subgroup Multi@10; report other metrics
including any old-line overlap among raw top ten and paired W/T/L, stratified
repo bootstrap percentile 95% intervals (10k, seed 20261223). No superiority
claim if interval spans zero. Startup through neutral, warm and RSS descriptive
only; shared machine, not a latency gate. Report errors and insert-only counts.
Release aggregates only. Small recent projects and commit-subject proxies are
not representative of all repositories or natural developer queries.
