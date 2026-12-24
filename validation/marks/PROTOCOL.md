# D+ fixed-context mark localization, prospective and single-use

Does ONE narrower mark per context identify old edit ranges better than BOTH
(a) the original ranges and (b) strong lexical single-line marks? Independent
study of callers consuming the released MCP interface, not a change to RepoMap
or a product benchmark. No claim about changing file order, coverage, lines
**read**, answering questions, solving tasks or latency. Keep the original
context: a narrow mark on its own will necessarily sacrifice overlap. No credit
for the union of context and mark. The **only** hypothesis here is MOSAIC,
not alternative read plans, file models, or subsets.

## Freeze before any discovery

- Use Linux x86_64 `cargo build --release --locked` at
  bf30095195bae336dd903906f4d25e7a92a44010; SHA-256
  0c5ff85c202907942f0dd957c8b1ba7af90c79ee0d676ed1d5a0c4b55fc5776c.
- Both marks from `mosaic.predict` frozen at 3a4bdcc, weights from
  51621540196 archived at 65ce5ec, SHA-256
  42b64cb3533922875963347e21fe5920e35d2c9d1dccad0034da72b85dc4f44c.
  One prediction in each raw slot up to ten inclusive (duplicates too), in
  the same order, same file, subset of that range, same unmodified contexts.
  Width 1 for lexical and 1–16 for MOSAIC. No fitting, changes or calibrations.
- Publish this protocol and executable study scripts before collection. No
  looking at subjects, paths, gold, projects, source, or intermediate scores;
  custodial scripts emit only status/counts/digests. No SWE samples or queries.
  No outcomes used to select projects. Stop for structural failure, no retries
  on cases. Publish `SEAL.json` binding the exact ordered manifest digest and
  two local engine model hashes **before any engine request**.

## Sampling (custody.py and ../reads/collect.py)

Take first 80 GitHub search results by stars per language for public nonfork
unarchived repositories, ≥4 stars, 300–5000 KiB, created March–July 2026 UTC
(disjoint from earlier August–December D+ frames). Enabled, matching primary
language, safe name only. Same 16 languages and order, case filters, old file
and diff rules and name exclusions as [reads](../reads/PROTOCOL.md), at most
24 nonexcluded attempts per language. Add owner exclusions by login from
explicit sets (training, other study pins, DEV, SWE and D ledger), and scan
64c482d and 40bbf26 trees and blobs for full names too. This cannot exclude
all copies, renames, human exposure or foundation model overlap. Resolve by
descending stars then full name; round-robin one success per remaining
language (try to exhaustion), owner collisions resolved by attempt wave then
language order, append successes in language order. Require 96 projects
with distinct owners by login and numeric ID, ≥13 primary languages or abort.
Consecutive blocks of 16 form administrative strata A through F.

Per project, default branch first-parent up to 60 commits, author and committer
dates Aug 1–Dec 23 inclusive, UTC. First two qualifying single-file and first
three multi-file cases with distinct informative printable subjects (query).
Target files = all 1–5 modified regular sources passing the D+ filters; exclude
additions, deletions, tests/docs per path rules. Target intervals = nonempty
old spans in `git diff -U0` of old vs new blobs. Manifest binds frame digest,
project name, language, creation date, head, commit and parent IDs and hashes
of subject, targets and parent source inventory. Inert bare Git, HTTPS only;
never check out, execute upstream code or run hooks. Fresh private directories
with only regular parent sources, no enclosing Git discovery, clean engine
environment. Keep Git objects and frame private.

## Measurement and decision

480 queries, 288 multi-file. Shared search per case via `reads/compare.session`:
fresh MCP and cache, hybrid enabled, neutral `initialize application`, three
calls limit 100 (JSON no content), then both plans for each. Only first trial
scores. Four workers, three Rayon threads per engine, one Torch thread CPU.
Median and nearest-rank p95 of per-case measurements (median of three warm or
client calls, four MCP RSS samples). First = launch through neutral. Client =
combined marks including file reads, excluding model load, not a product timing.
Errors score misses; no partial study scoring. Report all results, even failure.

Success **requires all**:

1. Exact-any in ten raw slots (file + both old endpoints; at least one match)
   over all 480 cases: paired lower 95% bound >0 against **each** comparator.
   Same stratified paired repo percentile bootstrap as reads (10,000 resamples,
   seed 20261223); intersection gate, not best of two.
2. Higher net multi-file exact-any count than **each** comparator.
3. Zero errors and no containment/order violations on any trial.

Report wins/ties/losses and intervals also on exploratory secondary measures:
exact-all (all nonempty labels), any/all overlap, multi-file exact-any/all.
Insertion-only files remain file targets but have no range labels. Entirely
insertion-only cases score zero on every range metric. Report matched label
counts including multiline, total inclusive **marked** lines and shared file
metrics (All@10 first ten distinct files and complete raw-ten paths) separately.
No inference from exploratory slices. This is Git-subject localization on recent
small projects, not general issue localization; primary language isn't per-case
parser support. After measurement publish a retirement commitment with all
three data digests before releasing pins, opaque trial observations, aggregate
and replay instructions. No reuse for development, no publishing source, file
paths, subjects or upstream diagnostics. Post-retirement replay by exact Git
pins only; record rebuilt binary digests explicitly if different.
