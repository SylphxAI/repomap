# Value-flow ranker (research only)

```python
from valueflow import Index
idx = Index()
idx.refresh(files)  # dict[str, bytes], paths relative to one pre-change tree
full = idx.rank(query)
control = idx.rank(query, collapsed=True)
```

Returns up to 100 distinct source paths, score descending then path ascending, or `[]` without evidence. Refresh replaces the tree. Only syntax summaries matching `(path, SHA-256(bytes))` in the previous refresh are reused, in memory. Imports, names and query scores never carry across trees. No subject import, execution, disk reads, logging or dependencies outside Python 3.11's standard library.

Unlike test retrieval, this starts from issue API names, example invocations and named parameters. A local AST pass tracks formal slots, execution control and individual call results as separate bits. Calls bind influenced actuals to positional/keyword formals. Returns resume at the corresponding call site only. Unknown calls may pass inputs through. **Collapsed** uses the same queries, seeds, bindings, graph and scoring but expands any influenced formal slot to all formal slots on function entry, including at the seed. It preserves control and return-site identity.

A bounded forward search discounts ambiguous seeds, depth and fan-out. A file gets proximity credit plus a necessity proxy for each matching endpoint (another named API, exception, or output text): the fraction of weighted discovered routes containing that file times the best route's weight. This includes endpoints, deduplicates repeated files and avoids rewarding many interchangeable routes. Exception/output matches also receive small direct credit.

Limits: first 8,192 query characters, 16 seeds, 256 states per seed, 9 visits per route, 32 successors per state. Skips conventional test paths, non-`.py`, invalid UTF-8/syntax, paths over 512 characters and files over 512 KiB. Function budgets include 128 calls, 128 formals, 128 arguments per call and 64 recorded events. Approximate, not a proof of reachability: simple imports and receivers only, branch unions, one-pass loops, no general heap, closures, recursion or dynamic dispatch. Homonyms, prose mistaken for code, unsupported constructs and truncation can change the ranking. AST parsing is not a resource sandbox.

Synthetic checks from this directory: `python3 -B -m unittest -v test_valueflow`.

## Python DEV screen

Freeze before `bench.yml` dispatch. Protect native first five; no additional slots. Offered pool = first five distinct paths from flow not in native top ten. Sum 1/(5+zero-based rank) across the two lists (missing contributes zero); take challengers by descending sum with flow tie break. Up to three strict improvements over weakest unprotected original incumbents (evict later on ties). Keep surviving originals in order, then append challengers. Run identical logic with collapsed ports. Use the existing open 182 Python queries, all targets, **not** tests-filtered. No SWE or sealed evaluation. `offered5` is a labelled upper bound with a perfect selector respecting prefix and swap limits; not a measured improvement. Require ≥11 recoverable **and** ≥11 net additional All@10, positive multi-file net and higher All@10 than collapsed to justify extending to another development panel. Otherwise reject. Report cumulative refresh and query time and peak Python process RSS (includes unrelated work, excludes subprocesses), not product overhead.
