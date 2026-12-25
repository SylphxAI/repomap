# Local graph latency and localization: evidence index

December 24–25, 2026 UTC. Research records, not release notes. **Only the runtime work landed.** We have not demonstrated 93% complete file recall, generalization of a new ranker, or more real bugs fixed. The following comparisons use different commits. Do not combine their best columns as one system.

## Cross-check the primary receipts offline

[Immutable inputs and computed summary](audit.json) · [audit source](audit.py). From this validation directory with Git history and Python 3.11:

```sh
git fetch origin refs/heads/validation/t3840-perf refs/heads/validation/t3840-real
python3 -B audit.py > /tmp/repomap-audit.json && diff -u audit.json /tmp/repomap-audit.json
```

This checks records, **not** predictions. No model or case data are opened for inference, no external service is needed after fetch. The script checks historical ordering and selected freeze digests, the D+ seal vs the published retirement commitment, aggregate counts and paired identities, four paired runtime summaries from timings (cached = samples after first), 12 paired load rounds, and agent accounting and gates. It does not independently reconstruct labels, intervals, inference, or custody. See each study for replay scope and instructions.

* Mark rows: `[native, lexical, learned, n]`, `exact` = any exact, `line` = any overlap. Rank rows: `[2.0, separate candidate, n]`. Failed Verified transfer and zero multi exact-all are intentional parts of the record.
* Agent rows for the [Go tag study](https://github.com/SylphxAI/repomap/tree/65dc9342a26e59c5d7dd5a1186e245c2b1b3a2d4/validation/agent/route): `[solves, tokens]`, plus `[sites advantage in percentage points, token savings %]` on each comparator. High ambiguity (88) is primary, moderate (26) and simple (24) are controls, pooled (138) includes all three. Prototype `336702e`, **not** a measurement of #225 or a general bug-fixing agent.

## Shipped code

[#225](https://github.com/SylphxAI/repomap/pull/225) merged at `bf30095195bae336dd903906f4d25e7a92a44010`. [Queue checks](https://github.com/SylphxAI/repomap/actions/runs/51539284381) include macOS, Windows, Linux, Lean and Kani. [Search](https://github.com/SylphxAI/repomap/actions/runs/51537089453) macro NDCG@10 0.8695 / 0.8806 (63 public / four large repos) matches 2.0 at this precision. Not a paired 2.0 runtime measurement.

[Runtime pair](https://github.com/SylphxAI/repomap/actions/runs/51536015015) | [data and toolchain](https://github.com/SylphxAI/repomap/tree/04afe46c38b5b3f32a7366ee702132f4fa179321/validation/results/51536015015). Compare `f1ae924` (2.0) vs `19a5465` (same production crates as merged). Four alternating snapshot pairs: mounted Django first CLI median 19.394 → 16.893 ms; total private memory of 64 independent mounted processes 880.703 → 793.656 MiB. Without mounting, first CLI with cache 575.482 → 564.325 ms. All four median p95s improved in 12 paired load rounds; median paired QPS gains 4.64–16.28%. No guarantee about every trial, cold build or host.

Held single-buffer editor: 1,000 alternating replacements in a synthetic 2,001-file Python repo, 121-line buffer, median 431 µs, p95 443 µs, max 872 µs including parse (`edit.log`). Fixed base, supported graph deltas only: rebuild-required changes return errors. Not filesystem notification, search-index refresh, or arbitrary keystroke latency.

## Localization — rejected code, not #225

All@10 requires **all** existing target paths in the first ten distinct files. Multi uses only tasks with multiple target files. Overlap and exact require **one** matching old-side interval within ten raw spans, with duplicates consuming slots. Exact is not all hunks or necessarily multi-file. Insertion conventions differ (Verified anchors, D+ excludes pure insertions from range credit). Panels and queries differ; no pooling.

|Paired vs 2.0|All@10|Multi|Overlap|Exact|
|---|---:|---:|---:|---:|
|[Verified](https://github.com/SylphxAI/repomap/blob/15de5b73eca12b05757b60b605e2d69c3ecec577/validation/results/verified-aggregate.json), 500|437→439|40→40/71|279→286|28→35|
|[First D+](https://github.com/SylphxAI/repomap/blob/1224a469af4ac1e291d5c934b1fa8903cde7a7b1/validation/blind/RECEIPT.md), 120|74→74|33→33/72|59→62|2→2|
|[November D+](https://github.com/SylphxAI/repomap/tree/ed374ee0bfa2f0d050976f80217951eef9ce1e45/validation/fresh), 120|73→73|32→32/72|48→47|4→2|

* [Verified CI](https://github.com/SylphxAI/repomap/actions/runs/51489159318), [paired scorer](https://github.com/SylphxAI/repomap/blob/7a1856db3c8b3981b9cc19dd3bd616c09a5a280c/bench/localization/verified_probe.py). Two file wins, zero losses, both wins on single-file tasks. From the 2.0 baseline 93–95% requires 28–38 **net** additional complete results among 63 misses. There are 32 single-file and 31 multi-file misses; even perfect singles with multi unchanged give 469/500. A hit on **any** file (466/500 already in 2.0) is not this target.
* Both D+ panels were sealed before scoring and are retired. First: 24 projects, 13 languages, fallback frame, **not replayable** after loss of private inputs. November: 24 projects, 16 languages, `c8bd05b` candidate, opaque trials and Git pins available after retirement. See linked instructions for offline verification and full replay. Neither panel supports superiority. Do not use for tuning or another blind claim.

## Where file recall is lost

Computed from the native control in [open development data](train/results/51553380347/summary.json), not Verified or a blind estimate. Core removes tests from lookup and gold and skips empty gold. The middle two columns partition misses by whether all targets occur in the returned 100 raw hits. Even a complete set there may be too large to fit in ten. Reordering cannot repair absent paths.

|Panel|Complete at ten|All in 100 but not ten|Not all in 100|Misses on multi / total misses|
|---|---:|---:|---:|---:|
|Reports|61/82|16|5|18/21|
|Python reports|141/182|29|12|20/41|
|Subjects|222/514|169|123|226/292|
|Subjects core|281/444|93|70|115/163|

[Native tree](train/results/51553380347), [conditional companions](train/results/51558301810), [passage walks](train/results/51565967676) and [independent streams](train/results/51569134511) each missed the cross-panel gate. Example: the tree improves history subject complete hits 222→277 but loses 281→277 with tests removed, and 61→53 on reports. Development results are exploratory and reused. No new blind evaluation based on these results.

[Scope experiment](train/results/51567104721): exact and overlap rose, but at 14–59% more lines. On Python, 139/182 already have every path in ten raw slots; only 3/182 have every old range exactly and 0/40 multi. Correct paths do not imply usable edit coordinates. The earlier lens run has a [representation error](train/results/51560910043); use the corrected 41-feature runs only.

## Actual offline model calls

CPU llama.cpp, Qwen2.5 Coder 7B unless noted, no cloud inference. Charged prompt + generated tokens, failures retained. See linked protocols for hashes, execution constraints and comparisons.

* [Historical defects](https://github.com/SylphxAI/repomap/tree/82c07154d77b3f6e3de74f94f7a3208d7250fb9c/validation/agent/seven-receipts): 1/8 for each arm on restricted expression repairs. Opt-in excerpts save 36.8% vs 2.0 but show one fewer faulty line. [Historical statement replay](https://github.com/SylphxAI/repomap/tree/82c07154d77b3f6e3de74f94f7a3208d7250fb9c/validation/agent/py13-receipts): 1→2/16 matches, not tested repairs.
* [Cross-file migrations](https://github.com/SylphxAI/repomap/tree/82c07154d77b3f6e3de74f94f7a3208d7250fb9c/validation/agent/migration-receipts): 0/20 in all three arms. Matched projection reduced the apparent token advantage from 74.6% to 8.8% with four additional visibility losses.
* [Injected boundary regressions](https://github.com/SylphxAI/repomap/tree/82c07154d77b3f6e3de74f94f7a3208d7250fb9c/validation/agent/boundary-receipts): exact restoration plus behavioral checks, 135 model calls. Merged graph + client projection 8/45 for 16,046 tokens, vs definition lookup 1/45 for 29,400, extended lexical + same projection 2/45 for 61,492. Synthetic named-API tasks, one constrained action, 31 invalid graph choices, six graph successes in one module. This compares workflows, **not a solve-rate improvement of #225 over 2.0**.

* [Go migrations](https://github.com/SylphxAI/repomap/tree/a495bcd89edce80713a82753e7b3286622a198b2/validation/agent/gochange/receipts): 1.5B agent, 77 multi-file standard library changes, 324 inference calls. Exact client edits + type checks on primary 50 with ambiguous bindings: `impact` 35 solves vs 10 on 2.0 `trace`, but only 10.21% lower token total, missing the joint target. Vs `rg`, 35 vs 0 and 59% lower, but loses 4 solves on the secondary simple stratum. Model **always chose ALL**; even the retries added no value. Evidence of menu quality, not proof of agent reasoning. No effect attributed to #225.

## A development gain that did not transfer consistently

[Line-constrained read plans](train/results/51571855002) improve exact and overlap on every open DEV panel without increasing raw lines or changing file slots. On multi-file edits, any exact old range moves 10→30/261 for subjects, 4→6/41 for reports and 2→4/40 for Python. Still no complete multi-file exact hits in either report panel. Frozen model, offline simulation only; success must survive a semantic and cost audit and a new sealed trial, not another pass over retired panels.

**Update:** [Prospective D+ reader trial](reads) passed its primary test: exact any 7→13/240 (+2.50 pp, paired 95% interval +0.83 to +4.58) on 48 new projects across 16 languages. Multi exact any 2→4/144, exact all old 0→1/144, inconclusive. No path changes; −5.6% lines, but median 59.56 ms added client computation and reads. This is a research client, not part of #225.

**Final replication:** [Locked Verified pair](replication) did not confirm that exact gain. Exact any 28→23/500 (6 wins, 11 losses), multi exact any 2→2/71 and multi exact all 0→0/71. Overlap any 279→285; All@10 still 437. Added p50 80.39 ms for 2.18% fewer lines. Reject for release. No tuning on Verified or retired cohorts.

## Further open experiments

* [Python bindings](https://github.com/SylphxAI/repomap/tree/c148e97/validation/agent/binding/receipts): 252 episodes, 1,489 local model calls, 84 changes. Against 2.0, #228 reduced ambiguous-task tokens by 36.40% but the same single task out of 64 was solved. Six required sites missing across five tasks. Not a joint gain.
* [Ancestor descriptions](train/results/51579658076), [contrastive slices](train/results/51583362662), [conditional interval predictions](train/results/51583483642): none cleared their respective development gates. No product, Verified or blind claims.
* [Go replication](https://github.com/SylphxAI/repomap/tree/728e10a/validation/agent/revise/receipts): 138 changes in other Go distribution packages. 698 local 7B calls including real type-error feedback, symmetric lexical fallback. On 87 ambiguous tasks #226 `impact` 27 solves vs 2.0 `trace` 15 and `rg` 11; 14.00% / 26.67% fewer tokens respectively, below the joint target. Accepting every offered site without inference would do even better (44 with impact). Not evidence about open-ended fixes or #225.
* [Semantic substitutions](train/results/51589736467), [structural gaps](train/results/51592375482), [within-project calibration](train/results/51594915135) and [edit direction](train/results/51600519218) did not yield consistent gains across open reports and subjects.
* [Edit templates](train/results/51602078096) and [cross-encoder](train/results/51603324499) failed open gates. [Line-level Go arm](https://github.com/SylphxAI/repomap/tree/9817f5d/validation/agent/revise/lines), on the same development cases, solved 30/87 ambiguous changes vs 15 with 2.0 and 11 with rg. −17.16% and −29.36% total inference tokens; not the joint target. Automatic menu acceptance 69 vs previous 44 without line projection. Not a new-project test.
* [Residual Go study](https://github.com/SylphxAI/repomap/tree/58f30ce/validation/agent/residual/receipts): 532 episodes and 909 local 7B calls on a disjoint package sample. On 78 ambiguous tasks, both `impact` and experimental site projection solved 23, versus 13 for 2.0 and nine for `rg`. Site projection saved 16.54% / 24.97% inference tokens respectively. Missed the joint goal; not shipping that prototype.
* [Conditional likelihood](train/results/51606970947), [history intervals](train/results/51608968759), [convolutional edit forecasts](train/results/51611059317) and [report interventions](train/results/51613775092) all failed open gates. Forecasts raised exact-any 4→9 and 6→13 but cut overlap 34→27 and 78→53 on development reports and Python respectively. No further blind or Verified test of those methods.
* [Companion model trained on 24,580 changes](train/results/51619099550): history subjects multi-file complete 66→99/292 on open DEV, but both issue panels lost two complete hits. Did not advance.
* [Real declaration fixes](https://github.com/SylphxAI/repomap/tree/40bbf26/validation/agent/declarations): 192 offline calls over 48 historical edits. Focus saved 39.74% vs 2.0 context but solved 4 vs 6, tied compact lexical at 4. No reliable joint benefit.
* [Edit highlighting](train/results/51621540196) keeps the ten contexts unchanged. Learned marks lifted exact-any 4→11/70 and 6→17/182 on open reports and Python; lexical marks alone hit 7 and 16. Lower mark overlap, almost no multiline hits. Passes development gate for testing, not a held-out result.

## Identifying the edit inside an existing context

[Prospective D+ mark study](marks) on 96 new projects / 16 languages passed both prespecified exact-any tests. One learned mark per result: 56/480 vs native coordinates 15 and lexical highlights 35. Multi-file exact-any 39/288 vs 11 and 24. **Zero** multi exact-all. Mark-only overlap 100 vs 229 native; retain surrounding contexts. Added median 85.82 ms including reads for both clients. No change in file rank or context length. Not shipped.

[Locked Verified replication](replication/results/51633726164) partially transferred: exact-any 28→51/500, multi 2→6/71 but lexical 45 and **6**, respectively. Misses the gate. Multi exact-all still 0. Overlap-any 279→112 for the marks alone. Retain all contexts. No change to 437/500 file localization. Not shipped.

## Screening for additional file wins

* [Stacked model on 5,249 opening issue reports](train/results/51630126738): All@10 61→64 on development reports but 141→140 on Python. Multi +1 on each. Rejected.
* [Joint edit sets](train/results/51637067427): ancestor bundles offered enough options for a perfect selector on both panels, but only 1 win vs 6 losses on reports, 6 vs 5 on Python and fewer complete multi-file hits on each. Rejected.
* [Python formal parameter flow](train/results/51641164211): All@10 141→134 on development Python (135 without formal slot identity), only five possible additional hits within the proposal budget. Rejected.

## More client edit evidence

[Go rename expansion](https://github.com/SylphxAI/repomap/tree/bcd16b7/validation/agent/extend/receipts) on third-party modules: 564 episodes, 972 local 7B calls. On 118 ambiguous changes, 51 exact edits with site projection vs 7 for 2.0, 3 for rg, 43 for impact caller. −29.66% inference tokens vs 2.0, −39.67% vs rg. Missed the joint threshold. Retrying with a diagnostic produced no additional solves on that stratum. A deterministic first-menu strategy solved 84 with site projection; not evidence of model superiority.

[Go argument migration](https://github.com/SylphxAI/repomap/tree/804536f/validation/agent/sign/receipts) on different modules: 488 one-shot local 7B calls. Of 87 ambiguous tasks, 24 exact typed migrations using site projection vs 4 for 2.0, 0 for rg and 18 for caller-level impact. −22.64% inference tokens vs 2.0, −40.90% vs rg. Again below the joint target. Accepting the exact menus with the right argument would solve 70. No improvement on the 35 simple tasks.

[Offline routing-tag migrations](https://github.com/SylphxAI/repomap/tree/65dc934/validation/agent/route/receipts) met the joint bar in the **predeclared high-ambiguity stratum**. 828 one-shot 7B calls on 138 synthetic migrations; 88 ambiguous. Direct reference lines (prototype `336702e`) solved 39/88 vs 4 for 2.0 trace (−48.42% inference tokens), 2 for rg (−61.04%), 9 for rg with lexical pruning (−47.34%), 30 for caller impact (−11.94%). Matched menu length alone solved 29. Audited typed edits, menus and charges. New targets but reused projects; **no gain on easier strata**, not open-ended bug fixes. Sampling inference tokens excludes retrieval and compiler costs.

## More development results

* [Native history signals](train/CURRENTS.md) in the training split improved 1108→1174/1922 (+3.43 pp) below the +5pp advancement rule. [Per-term matching](train/TISSUE.md) improved upon lexical baselines in training but failed against the product on open development reports: 61→61, Python 141→140, subjects 222→187.
* [Joint lexical, structure and history model](train/LATTICE.md) on the training screen: All@10 1,108→1,196/1,922 (+4.58 pp), multi 191→225/661. Short of +5pp; no transfer test.
* [Normalized edit-set likelihood](train/SETS.md) on the same training screen: 1,108→1,204/1,922 (+4.9948pp), multi 191→229. Six wins and one loss vs marginal ranking on the same predictions. Missed the gate without rounding, so not advanced.

* [Python caller obligations](train/results/51658924873) improved over collapsed caller expansion (133→135) but neither had more than two possible additional complete hits with these offers. Native 141/182; rejected.

## Training screens, not benchmarks

On six reused development projects from the 23-project Story training material, native complete-file hits 1,108/1,922 (191/661 multi). [Lattice](train/LATTICE.md) 1,196 (225), [Sets](train/SETS.md) 1,204 (229) and [edit index](train/DELTAS.md) 1,189 (220) all missed their gates. Sets missed +5pp by **one** hit. No advancement or benchmark evaluation.

[Redundancy adjustment](train/VOTES.md) tied Lattice at 1,196 complete, multi 230 vs 225. Only one more complete hit than permuted weights. Rejected.

[Cross-encoder](train/ALIGN.md) 1,182 vs 1,213 control. Rejected. [Caller-origin migration](https://github.com/SylphxAI/repomap/tree/d594315/validation/agent/origin/receipts) 119 new targets in reused projects: zero solves across all six arms, even on simple tasks. Don't mistake high menu accuracy (54/71 primary) or -27.24% agent tokens vs trace for a solve win.

[Partial-query support](train/PERTURB.md) passed the training screen (1,208 complete and 230 multi). In [development CI](train/results/51691025516), Python 141→155/182, multi 20→26/40, **but** other long reports 61→62/82, multi 25→23/43 and subjects 222→195/514. Rejected; not a Python deployment result. [Direct action loss](train/SURVIVAL.md) did not help on the training screen (1,190 and 223).
