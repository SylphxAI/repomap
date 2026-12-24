# Source localization prototype

The prior search chose files before inspecting source. Its line scorers could
miss a call's arguments on continuation lines, and a duplicate could spend a
second slot without explaining anything new. Keep retrieval and its filters,
but let verifiable statements compete **before** the final cutoff.

- Treat a query as at most 64 distinct identifier/title facts. Union facts
  across the indexed syntax span, not across unrelated lines. Prefer named
  locations, the old operand and copied operations lexicographically. Abstain
  at tied sites rather than inventing a line number.
- For each remaining fact use `ln(1 + (N+1)/(df+1))`, where `N` counts
  inspected files and `df` counts files with eligible witnesses. Greedily
  select the declaration with most *uncovered* evidence, once per file.
  Preserve prior order on ties and in the remainder. This is coverage, not
  a collection of boosts; scores retain their prior rank slots.
- Edit hits can narrow directly. Reports keep the owner and offer inspection
  spans, except at explicit source positions. Symbol IDs and declaration
  bounds remain authoritative for writes.
- No extra retrieval or parsing. Inspect at most 48 rows and 12 files, with
  separate 256 KiB budgets for indexed file sizes and scanned symbol bytes.
  Reuse digest-verified source for snippets. Short discovery skips the pass.

Limits: inaccessible, stale, oversized, and Kotlin byte ranges cannot supply
witnesses. Exact identifiers miss synonyms; a pasted symptom can outrank its
cause. The existing shortlist still limits recall. No measured latency or
quality claim: the tests exercise invented projects and invariants only.
