# Go rename agent: more solves, 29.66% fewer tokens vs 2.0

The [primary criterion](../README.md) at `c8a0c8e` was a **joint** improvement, including ≥30% fewer tokens vs each baseline. **Not met**. Do not round the trace comparison into a pass.

All 564 scheduled episodes, 972 local 7B calls. Checked both binary digests, replayed all menus, prompts, request hashes and compiler checks. No retrieval errors. Included final invalid actions (6 rg, 5 trace, 4 impact, 4 sites). Costs are prompt plus generation, counting retries. Compiled here means checked in memory with Go's type checker, not a build or a behavioral test.

|Arm|Ambiguous /118|Tokens|Simple /23|Tokens|Pooled /141|Tokens|
|---|---:|---:|---:|---:|---:|---:|
|rg|3|72,101|15|6,588|18|78,689|
|2.0 trace|7|61,842|15|6,588|22|68,430|
|impact caller|43|47,672|15|6,501|58|54,173|
|impact sites|51|43,498|15|6,701|66|50,199|

**Ambiguous tasks:** paired sites vs 2.0 44 wins, 74 ties, 0 losses, +37.29 percentage points [24.54, 53.52], 29.66% fewer tokens [22.43, 40.83]; vs rg 48/70/0, +40.68 pp [26.43, 59.46], 39.67% fewer tokens [33.99, 48.93]; vs caller 9/108/1, +6.78 pp [1.85, 15.69], 8.76% fewer tokens [2.68, 19.41]. Descriptive 95% paired bootstrap by module, 22 clusters with very uneven sizes. Site-vs-caller solve gain did not appear on the [previous replication](../../residual/receipts). No extrapolation to historical issues or comparison with compiler-assisted refactors.

|Ambiguous first attempts|Full visibility¹|Automatic²|Correct name|ALL|ALL over both attempts / calls|
|---|---:|---:|---:|---:|---:|
|rg|118|0|111|83|172/233|
|2.0 trace|74|6|110|83|176/229|
|impact caller|94|71|108|75|136/193|
|impact sites|94|84|107|73|128/184|

¹ Including fallback to rg for empty menus (55 trace, 8 caller, 8 sites). ² Exact first menus with a deterministic name. All primary agent solves occurred at the first attempt. No additional primary solves from the expanded retry. Automating the whole proposed edit rather than asking the model would do better on both impact arms. No independent contribution attributed to #225.

From `extend/`, `python3 -B score.py | cmp - receipts/results.json` checks the redacted witnesses. For full menu, request and compiler replay, fetch per [FRAME](../FRAME.md) and run `python3 -B score.py --check /absolute/old /absolute/new | cmp - receipts/results.json`. See [protocol](../README.md) for running fresh inference, then `python3 -B score.py --export --check /absolute/old /absolute/new` in a scratch checkout (overwrites receipts except results.json). Model generation need not be bit-reproducible across systems.
