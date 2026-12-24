# Counterfactual reverse callers (research only)

```python
from contracts import Index
idx = Index()
idx.refresh(files)  # dict[str, bytes], paths relative to one pre-change tree
full = idx.rank(query, seeds)
control = idx.rank(query, seeds, collapsed=True)
```

Use the first five distinct native paths in native order as seeds. Both arms return up to 100 distinct non-seed caller paths, highest score first, path ascending for ties, `[]` without edges. Test files are eligible. Refresh replaces the tree, reusing only syntax summaries for identical path and SHA-256 from the previous refresh. Python 3.11 standard library; no subject execution, imports of subject code, config loading, file reads, or labels.

## Hypothesis

An issue may imply a change in what an API requires or promises. Callers relying on the affected part of the old contract are more likely to need edits than otherwise similar callers. The index records seed function and method signatures, explicit tuple returns and raised exceptions. Reverse edges use call names with confidence from top-level imports, aliases, simple constructed receivers and definition ambiguity. `__init__` is modeled as a class call.

- A mentioned formal suggests supplied arguments matter. A rename points to keyword users; moving to keyword-only points to positional users. A required argument or changed default points to omissions. Star expansion is uncertain.
- Result changes favor consumers over discarded values. Tuple changes favor unpacking and indexing; boolean or null changes favor guards and comparisons. Follow an immediate `await` and one single-assignment local binding.
- Exception changes favor surrounding handlers, especially those naming a queried or explicitly raised exception.

Both arms weight the same APIs by seed order and query matches to API, owner, parameter and exception names. Multiply this by edge confidence and the strongest applicable obligation fit (neutral if none). **Collapsed** replaces only fit by one, bypassing site satisfaction entirely. It uses no full-ranking output. No edge is deleted by fit; the 100-path cut comes after scoring. Per file, use the strongest site per API, then the best API plus 18% of the next three scores. Repeated calls alone do not add votes.

## Limits and checks

Only the first 8,192 query characters, UTF-8 `.py` files up to 512 KiB and paths up to 512 characters. Skips parse failures. Parsing is not a resource sandbox. Direct callers only; no general dispatch, scope/shadowing analysis, re-export tracing, transitive wrappers or flow-sensitive local analysis. Exact tokens can confuse prose with code, miss synonyms or imply contradictory edits. A high score is not a proof of breakage. No measured effectiveness claim.

From this directory: `python3 -B -m unittest -v test_contracts`. Synthetic tests include reversing a ranking by changing only the issue, replacing the fit function with a failing mock during control scoring, receiver and import resolution, refresh invalidation, and seed exclusion.

## Frozen ceiling test

CI manual dispatch of bench.yml. Open Python DEV only (same 182 reports); full native including tests, no blind or Verified evaluation. Use [the previous selector](valueflow_eval.py) unchanged on both reversed orders. Offer the first five new distinct callers, protect the leading five native paths; substitute up to three against weaker incumbents using the sum of reciprocal ranks with offset 5 (0-based). Tally complete, multi and changes. `offered5` is an optimistic ceiling without losses using these offers and limits, not realized gains. Require ≥11 extra possible, **and** ≥11 extra net complete results, more multi complete, and higher complete count than collapsed to investigate further. Otherwise reject. No rerun or alternative selection on failure. No performance inference.
