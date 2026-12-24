# D+ November — prospective, single-use change localization study

Standalone validation only; not a CI benchmark. Freeze and publish this protocol,
collector, harness and scorer **before fetching candidates**. Compare these
trusted Linux release executables, in order (Git revision and SHA-256):

* prior: f1ae924b00324149ce53b9a07256b5a65618d17b
  `7189017e44367d820476db78a8b59beec3e3fc9a7ebd42bcdb66675754101ea9`
* candidate: c8bd05b5d961421c6562faeefacefbd4ac513a51
  `4ba7fc8a3d6838cb0b8667c74b43ddff1b08015326555aad5f01919ba40515bb`

No tuning, interim scores, label/subject/content inspection, outcome-based
replacement or retries. The panel is not available to developers during the
study. Stop on structural failure. No SWE tasks.

## Frame and eligibility (executable definition: collect.py)

Use the first 50 GitHub repository search results per primary language, sorted
by stars. Public, nonfork, unarchived, enabled, created **November 1–30, 2026**
UTC, ≥4 stars and 300–5000 KiB. Freeze the filtered metadata privately. Exclude
case-insensitive full names in both frozen trees (all paths and blobs), including
explicit sets for both SWE manifests, the 24 D ledger identities, and all 82
DEV rows in `4aa3cfe:scripts/dev_localization.tsv`. The previous D+ frame
was created exclusively Dec 1–22, so creation timestamps disjoin those
identities; the previous private pins are unavailable. Skip apparent mirrors,
benchmark suites and related projects by name. This is not a guarantee against
copies, renames, prior human exposure or training overlap.

Take 24 successes, unique owners by login and numeric ID, ≥13 primary
languages or abort. Fixed order: Python, Rust, Go, TypeScript, Java, Swift,
Kotlin, C++, C#, JavaScript, PHP, Ruby, C, Dart, Scala, Lua. Per language try
up to 24 nonexcluded projects by descending stars, tie by full name. In each
round take **one success per remaining language** (skip failures until success
or exhaustion). Resolve owner collisions in attempt-wave then language order.
Append successes in language order; repeat round-robin, truncating at 24.
Consecutive blocks of eight form administrative strata A/B/C.

Use default-branch first-parent history (up to 60), single-parent commits
only, both author and committer dates Nov 1 through Dec 23 inclusive, UTC.
Use distinct informative printable Git subjects verbatim per project, with
unchanged D+ length and noise filters. Gold = all modified existing regular
source files passing the same extension/exclusion rules (1–5); additions,
deletions and non-source files aren't targets. Use old line ranges from
zero-context diff hunks, no credit for pure insertions. First two qualifying
single and first three multi per project. Skip unavailable or insufficient
projects; require readable regular parent snapshots ≤128 MiB of included
source per case. No search-based eligibility. Primary language is not a
per-case parser guarantee; retain unsupported extensions as in D+.

Only inert bare HTTPS fetches and raw blob reads. No checkout, hooks, external
diffs, untrusted configuration, symlinks, submodules or execution. Materialize
regular source only, in private disposable directories; clean environment and
no enclosing Git discovery for engines. Keep raw Git objects and frame private.

## Commitment, run and retirement

Publish `SEAL.json` binding the exact manifest SHA-256 and the same local
model fingerprints as D+ **before any engine request**. The manifest commits
to the ordered Git pins plus digests of the filtered frame, each subject,
gold and parent source inventory. On the fixed panel, run one fresh MCP
process/cache per case and arm, alternate arm order by case, hybrid enabled,
neutral search `initialize application` then three target calls (limit 100 JSON
without content). Only trial one scores. A failed arm counts as a miss, no
retries. No scoring until all 120 pairs are recorded. Four workers, Linux,
three Rayon threads per process. Startup through neutral, warm and RSS are
descriptive only on shared hardware; not latency gates.

Use byte-identical `score.py` from 811b85d. Primary All@10 (all gold files
among first ten distinct files); key subgroup Multi@10. Report all metrics
including old-line overlap among raw top ten and paired W/T/L; stratified
repo bootstrap percentile 95% intervals (10k, seed 20261223). No superiority
claim for intervals including zero. Report errors and insert-only counts.
Small recent projects and commit-subject proxies are not representative of
all repositories or natural developer queries.

After completion irrevocably retire this panel. Only then publish the public
repository names, Git commit pins and digests, opaque file/range observations,
aggregates and replay instructions. Never publish subjects, third-party code,
paths or upstream diagnostics. Post-retirement retrieval must use pinned Git
object IDs, never a new frame or moving HEAD. Rebuilt executable hashes must
be reconciled explicitly and distinguished from original bytes.
