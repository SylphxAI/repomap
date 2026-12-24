# Manual-page bridge (offline prototype)

`idx = manuals.build(work, base, files)` takes a local Git directory (bare or
non-bare), full lowercase parent OID and that parent's source `dict[str, bytes]`.
`manuals.predict(idx, q)` takes issue text and returns distinct positive paths
in descending score order, lexical ties. Reuse the index for queries at the
same snapshot only. No fallback or output cutoff.

The only Git reads are `ls-tree -r -l -z` at the supplied OID and `cat-file
--batch -z` on selected blob OIDs. No checkout, filters, rendering, includes,
network, or example execution. Use a complete local object store. Git errors
raise; a listing over 32 MiB abstains. In tree order take up to 2,048 unique
regular Markdown, reST or AsciiDoc blobs, each up to 256 KiB and together up
to 6 MiB. Skip common build, dependency, generated and history paths; reject
binary controls and invalid UTF-8. These are heuristics, not format validation.

Adjacent line groups (~480 bytes each) link prose to nearby inline references,
directives, calls and fenced or indented examples. Match distinct non-stopword
query tokens to prose, excluding reference names. Sum log inverse passage
frequencies (double first-line weight), square and divide by the square root
of `(12 + prose vocabulary size) * reference count`. Keep the best passage
per name to avoid counting repeated examples. Split that evidence among
source paths containing the name, multiplying declaration or stem matches by
four. Ignore names in more than 64 paths. Source scan: first 10,000 sorted
paths, 256 KiB prefix each, 50 MB total. ASCII tokens and approximate markup
can miss identifiers, mistake indentation for examples or link homonyms.

Synthetic checks: `python -B -m unittest test_manuals`.
No corpus quality or runtime claims.

Manual bench.yml dispatch on open DEV only, tests included. For an optimistic
ceiling, count additional All@10 results possible if a perfect selector could
choose any ten paths from the control top ten plus the first 2, 5, 10 or 20
new suggestions. Also count potential rescues outside 100 raw hits with
the entire native slate available (same ten-slot constraint). Not gains.
Reject this signal if even five proposals can't recover 5pp on either long-report
panel. For a fixed policy, take up to two challengers from the first five manual
results and substitute for the same number of trailing paths (protect top three).
Require ≥5pp actual complete gain and more multi hits on both report panels to
advance; history subjects diagnostic only. No SWE or D+ use here.

[Open result](results/51649509681/summary.json), revision `e0c9f43`: 0 wins
and 8/6 losses on reports/Python. Even the five-path rescue ceiling was just
two and one. Subjects 8 wins, 12 losses. Rejected; not for further evaluation.
