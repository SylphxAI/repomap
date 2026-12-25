# What did the rejected ranker learn?

**Diagnosis, no candidates.** [Perturb](PERTURB.md) lost multi-file coverage on two panels including a catastrophic loss on the short subjects. Before testing a new mechanism, quantify how much of the observed gain/loss could be explained by tests, edit priors and multiplicity. Keep these exploratory: repeated DEV, neither a holdout nor a model selector. No changes to the decision after these results; no SWE or sealed panels. Same inert inputs and scoring, no execution of inputs. Lock all six comparisons now.

1. Reproduce the aggregate in 51691025516. Stratify by any test among targets, otherwise multi vs single. Include all slates, count any removed/added tests and test slots. Never put labels into predictions.
2. Compare native, frozen Perturb, stable partition by test status (keep first two native), and a matched placebo. For each frozen ten, sample from the native slate **conditional on the same number of test and non-test files taken from each of rank bands 3–10, 11–20, 21+**. Use exact hypergeometric probability of a complete hit for random draws within all six cells. Compare expected additional wins and losses. No fit. Test status = path according to the existing native probe (not semantic ground truth).
3. Run two negative controls at inference only, same model and slate, original order of ties. No Git evidence at all; and history reassigned to the wrong files by a one-position rotation in native order (move all history for each path to the next within test-status group, wrap, singleton unchanged). Preserve the historical subject vocabulary and distribution of activity and coupling, not alignment with code or query hits. These are off distribution, **not** predictions from retrained ablations. Count how often every target is in the slate, how often touched by any in-scope history, how many snapshots provide at least 100 qualifying history records. No case inspection, no exporting model responses. Controls are not alternatives eligible for advancement.

## Diagnosis

[51692991452](results/51692991452/summary.json) at `dbcf4ca`, `bench.yml`, passed exact replay check. Complete hits, **not** per-file counts:

|panel|native|test partition|matched expectation|Perturb|empty history|rotated|
|---|---:|---:|---:|---:|---:|---:|
|reports (82)|61|61|50.73|62|59|58|
|Python (182)|141|141|122.03|155|144|137|
|subjects (514)|222|176|158.43|195|182|185|
|↳ touches tests (256)|58|10|15.26|19|11|15|
|↳ other multi (86)|28|29|19.55|34|30|29|
|↳ other single (172)|136|137|123.62|142|141|141|

* Subjects lost 39 complete hits on test-bearing changes and **gained 12** elsewhere. 297 test slots removed vs 15 added. Training deliberately excludes tests as labels. This distribution shift is material; it doesn't justify dropping these cases or claiming an overall gain.
* Long reports didn't have this problem (0 and 4 native test slots). Partitioning made zero wins or losses. Both panels generally had history (100 records in 82/82 and 180/182 snapshots). On Python, removing history reduces net +14 to +3; rotating it gives −4. On other reports, even with history the net was just +1, all singles now complete but multi **down**. No evidence that this model can be deployed safely or even that the Python advantage over the placebo holds against a properly retrained challenger.
