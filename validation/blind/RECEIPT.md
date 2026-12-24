# D+ custodian receipt — 2026-12-24 UTC

Registration `4305240`, collector `bace4c7`, manifest seal `758a787` pushed
before any search, runner `71d1368`. This is a separate, local paired study,
not a run of the project's CI benchmarks. Retire this panel from validation
of subsequent ranking changes. No cases were replaced after sealing.

24 distinct projects and owners, 13 primary languages, 120 unique subjects
and parent commits, 48 single / 72 multi, 269 modified source targets, 113
cases with old lines and 7 pure insertions. The first-page frame had 707
identities. At the selection boundary 36 failed eligibility and one Git
operation failed. No full-name matches to the prior D ledger or the tracked
trees of either revision; no short-name matches in candidate bench/scripts.
This is the registered **pre-cutoff fallback**, not a chronological holdout.
Subject filtering is heuristic: four subjects mention documentation but
all have actual source modifications. No test/spec keywords in selected
subjects. The source-only view omits untracked context and other file types.

Both arms returned 120/120 valid sessions; all three target lists agreed
within every session. 31/120 ordered raw hit lists differed between arms.
All@10 tied on every task (74/120); Multi@10 tied on every eligible task
(33/72). Raw top-ten old-line overlap increased from 59 to 62 (3 wins,
117 ties, no losses; +2.5 pp, paired 95% interval 0 to +5). Exact ranges
remained 2/120. No demonstrated superiority. Zero-width intervals reflect
identical observed paired outcomes, not population equivalence. Median
runtime figures in the aggregate are descriptive (four concurrent workers).
Both binaries independently reported the expected hybrid model on an inert
synthetic probe under the same environment; the MCP calls do not attest
model use separately per query.

## Replay boundary

The private frame, sealed manifest (including upstream Git pins), bare objects
and anonymized observations were outside version control in ephemeral storage.
**Correction, December 24:** that storage was recycled after both rescoring
checks. The aggregate, code and hashes survive; the private files are no longer
available here. Neither replay nor independent rescoring from this branch alone
is possible. The instructions below document the original verification only.
Manifest digest in `SEAL.json`. Do not publish those private inputs. Full
replay uses a separate fresh directory with the sealed manifest and numbered
bare stores, then `python3 -B compare.py ROOT PRIOR CANDIDATE MODEL_CACHE`;
never query the moving GitHub frame to reconstruct fixed cases. Use
`python3 -B score.py ROOT/results.jsonl` for offline rescoring of the original
observations. Recomputed scores matched the saved aggregate exactly. IDs in
the private receipt are synthetic; no query or source text is recorded.

SHA-256:

- Private anonymized observations: `d8e3bb069aaabc7df0f4bc72b43b28688ce6c154388ec4db84c8f9a2893b15a2`
- Aggregate (canonical compact JSON plus LF): `372bfa82615dbdd88c522e499acfa3625ef23d5a42e1ba807d4b6afa46e58383`
