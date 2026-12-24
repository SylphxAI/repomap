# D+ client reads — prospective, single-use change localization study

Standalone validation only; not a CI benchmark. Freeze and publish this protocol,
collector, harness and scorer **before fetching candidates**. Both arms use a **single shared** MCP search on
bf30095195bae336dd903906f4d25e7a92a44010, Linux x86_64 `cargo build --release --locked`,
SHA-256 `0c5ff85c202907942f0dd957c8b1ba7af90c79ee0d676ed1d5a0c4b55fc5776c`.
Control = native raw hits. Treatment = offline Python caller selecting read
coordinates only via `../train/budget.py` and `lens.py` frozen at c975c6d,
weights from 51567104721 SHA-256
b3a311cb9ca8c8d7e5bfee8cd3467c8cfcee1a9abbcd0cd85fb55c5d01b9b1d4.
No symbol, snippet, or product changes. Keep **every** path slot in order,
including duplicates. Keep all ranges after ten intact. No more total inclusive
lines in the first ten per request than the original (including duplicates).
No refitting. Does allocating the same budget improve exact localization?

No tuning, interim scores, label/subject/content inspection, outcome-based
replacement or retries. The panel is not available to developers during the
study. Stop on structural failure. No SWE tasks.

## Frame and eligibility (executable definition: collect.py)

Use the first 50 GitHub repository search results per primary language, sorted
by stars. Public, nonfork, unarchived, enabled, created **August 1–October 31, 2026**
UTC, ≥4 stars and 300–5000 KiB. Freeze the filtered metadata privately. Exclude
case-insensitive full names in any scanned tree (all paths and blobs), including
explicit sets for both SWE manifests, the 24 D ledger identities, and all 82
DEV rows in `4aa3cfe:scripts/dev_localization.tsv`. Scan both November arms plus 4aa3cfe,
bf30095, c975c6d, 82c0715 and ed374ee, including model training, open DEV,
agent and retired panel references. Earlier blind D+ projects were created
in November and December, so creation windows also separate the frames;
December pins are no longer available. Skip apparent mirrors,
benchmark suites and related projects by name. This is not a guarantee against
copies, renames, prior human exposure or training overlap.

Take 48 successes, unique owners by login and numeric ID, ≥13 primary
languages or abort. Fixed order: Python, Rust, Go, TypeScript, Java, Swift,
Kotlin, C++, C#, JavaScript, PHP, Ruby, C, Dart, Scala, Lua. Per language try
up to 24 nonexcluded projects by descending stars, tie by full name. In each
round take **one success per remaining language** (skip failures until success
or exhaustion). Resolve owner collisions in attempt-wave then language order.
Append successes in language order; repeat round-robin, truncating at 48.
Consecutive blocks of sixteen form administrative strata A/B/C.

Use default-branch first-parent history (up to 60), single-parent commits
only, both author and committer dates Aug 1 through Dec 23 inclusive, UTC.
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
process/cache per case with hybrid enabled. Neutral search `initialize
application` then three target calls (limit 100 JSON without content),
followed by three plans computed independently from their respective hits.
Only trial one scores. A failed arm counts as a miss, no retries. No scoring
until all 240 pairs are recorded. Four workers, Linux, three Rayon threads per
process. Startup through neutral, warm and MCP RSS are shared. Plan timings
include local file reads, not imports or loading weights. Descriptive only.

## Decision rule

Primary = at least one exact old interval in the first ten raw slots; use all
240 in denominator. Key subgroup = same on 144 multi-file edits. Success
requires primary paired 95% lower bound >0 and no observed net loss on
any-overlap, complete-path All@10 (first ten distinct files), no errors or
budget violations. Report all metrics, not just passes: exact and overlap on
**all nonempty** old intervals too. Pure insertions cannot score range hits;
a case with only insertions counts as a miss for every range metric. Report
paired W/T/L; stratified repo bootstrap percentile 95% intervals (10k, seed
20261223). Secondary findings exploratory; no superiority claims from intervals
including zero. Recent small projects and commit subjects are not representative
of all repositories or natural developer queries. A single correct point among
ten ranges does not make a solution or even a complete edit.

After completion irrevocably retire this panel. Only then publish the public
repository names, Git commit pins and digests, opaque file/range observations,
aggregates and replay instructions. Never publish subjects, third-party code,
paths or upstream diagnostics. Post-retirement retrieval must use pinned Git
object IDs, never a new frame or moving HEAD. Rebuilt executable hashes must
be reconciled explicitly and distinguished from original bytes.
