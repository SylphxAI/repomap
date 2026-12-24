# Independent Python signature-impact scorecard | 24 December 2026 UTC

T-4704 • wrk-t-4704-11717. This archive is separate from the product. Tested the **first** merged `feat/python-binding-impact` PR [#228](https://github.com/SylphxAI/repomap/pull/228): `e4b28697caf389c70062c60e466fd3fb3305ad6b`, not the moving tip. Baseline is its parent `bf30095195bae336dd903906f4d25e7a92a44010`. See [reproduction guide](README.md), [dated registration](commitment.json), [design](PRE), [measurement rules](PROTOCOL), [parent C2/C3 verbatim](contract.json).

## Finding

* **C2: meets the registered thresholds in both panels.** All 200 breaking edits and 200 controls were exact, including every newly invalid call (456/456), with zero wrong sites and zero false clears. In a separate ambiguity check, 8/8 reviews explicitly declined clearance. These are binding-only results on small static projections from real projects, **not** tests on entire checkouts.
* **C3: strict accuracy gain over baseline; no accuracy lead over the best external tools.** The candidate wins the registered end-to-end tie-break *on the measured workload*: on each panel it ties the best external exactness, matches the best control score and has lower empirical warm p99, also lower cold p99. **A robust latency advantage is not established.** Both paired warm 95% intervals include zero, and charging only the after stage reverses the order. The rule specifies observed p99, not a significance threshold. Do not infer a statistically separated lead, or credit a stronger win if that is required.

## What was measured

10 disjoint public projects per panel × 10 distinct migrations per project × 2 edits (signature with stale calls B; signature with repairs R). All 200 migrations use different (project, function) pairs. H replays **100 different Git parent → child changes** with original argument shapes and the corresponding real repaired shapes. C mutates different projects' signatures under genuine callers (20 renames, 20 default removals, 20 positional-only and 40 keyword-only changes), with constructed controls. The 195 H and 261 C new errors are all at source-derived sites. Added neighbors, prior errors and decoys are negatives only. See [origins](origins), [source checks](verified), [gold cross-check](goldcheck.txt), [H projects](hist) and [C projects](cf).

For example, `H000B` replays zulip/zulip [3f5f9a6](https://github.com/zulip/zulip/commit/3f5f9a6667e270feb16d983f37c4fd027f21e6b9): `linkified_id` acquires a required `type` between `id` and optional `lower`. Four old calls (including two with `lower=`) lose binding; `H000R` supplies the child call shapes. See [B outputs](raw/H000B) and [R outputs](raw/H000R). This does **not** say the commit shipped with stale calls.

| Migrations (overlapping) | H | C |
|---|---:|---:|
| Local / imported |69 / 31|13 / 87|
| Includes a real untyped body |29|35|
| Real keyword use |70|42|
| Multiple new bad sites |45|77|
| Mixed broken and still binding |10|100|
| Same-name other module |67|67|
| Already bad target site |50|50|
| Multiple calls on a line |0|9|

The 80 added valid C neighbors supplement 31 still-valid real C calls. All 37 still-valid H calls are source-derived. There were no splats in the scored panels. Groups are properties of a migration, shared by its B and R reviews. Exact per-project and subgroup totals, **including all opponents**, are in [summary.csv](summary.csv).

## Accuracy

Results identical cold/warm, including site sets and coverage outcomes. In each panel, breaks and controls are each out of 100; break counts also equal project-macro percentages because project sizes match. P/R are site-micro percentages including alarms on controls. `Incomplete` counts explicit non-completion; `under` uses insufficient checked calls (overlaps incomplete). No failed or timed-out reviews. See [per-review scores](scores), [rules](rules.txt), [audit](audit.txt), [paired counts](consistency.txt).

| Panel | Tool | Exact breaks | Correct controls | TP / FP / FN | P / R % | False clears | Incomplete / under (of 200) |
|---|---|---:|---:|---:|---:|---:|---:|
| H | bf30095 |11|13|63 / 0 / 132|100 / 32.31|2|173 / 176|
| H | **#228** |100|100|195 / 0 / 0|100 / 100|0|0 / 0|
| H | ty, Pyright, mypy, Pyrefly, basedpyright, Zuban (each) |100|100|195 / 0 / 0|100 / 100|0|0 / 0|
| C | bf30095 |3|0|44 / 0 / 217|100 / 16.86|5|187 / 197|
| C | **#228** |100|100|261 / 0 / 0|100 / 100|0|0 / 0|
| C | ty, Pyright, Pyrefly, basedpyright, Zuban (each) |100|100|261 / 0 / 0|100 / 100|0|0 / 0|
| C | mypy |95|100|256 / 0 / 5|100 / 98.08|0|0 / 0|

* Candidate positive and negative site locations reconciled **2,816/2,816** across the two states (including already bad targets, excluding decoys), no missing or extra locations. In each state 115 `arity` and 341 `binding` findings. No off-site predictions by any tool. Cold and warm are not independent replicates.
* Baseline had the right alarm set on 22 H and 16 C breaks before enforcing coverage. It silently cleared H068B, H094B, C001B, C005B, C045B, C075B and C095B. Incomplete/undercovered negatives don't earn control credit. Per protocol even a silent coverage shortfall counts against clearance unless explicitly marked incomplete.
* mypy missed the second call on a shared line in C015B, C020B, C045B, C070B and [C075B](raw/C075B). For instance the latter has two identical invalid calls on line 6 and only one reported location there. No line-level credit for the second site. Exactness gain vs mypy on C: +5 pp [1, 10].
* **Separate D non-clearance challenge:** on 8 splat cases in each state #228 explicitly incomplete 8, clear 0; baseline incomplete 7, clear 1 (D1); each external tool 6 silent, 2 with alarms (D2/D3), none explicitly incomplete. This is not a test of binding truth on dynamic values. D has no broken-site gold: disregard generic TP/FP/FN/accuracy fields there; the 2 alarms are not adjudicated false positives.

## End-to-end resources

Pinned release CLIs, same host, same edits, same core per edit for all tools. 408 edits × 8 tools × 2 cache states = **6,528** reviews, **11,424** CLI stages, one pass 13:14:13–13:20:01 UTC. 14 concurrent pinned workers (AMD EPYC 9454; shared 16 CPU quota, 24 GiB); 20 s total budget per review. Fresh private directories per edit and tool; process cold then repeat with application caches, no kernel cache flush or persistent service. Seeded shuffled edit order, rotating tool order. Seccomp offline, minimal environment, no studied software executed, imported, built or configured. See [run.py](run.py), [platform](platform), [contest log](contest.log), and [raw receipts](raw/).

Ordinary full `impact --changed --json` from Git HEAD → unstaged, including all other impact work. For a checker, both explicit before and after runs with separate caches count: new errors rather than all errors require a comparison. Current general Python checkers with direct binding diagnostics, including additional Rust implementations and the Pyright fork; untyped checking enabled (native in ty, explicit flags/config elsewhere). No type compatibility, lint or retrieval scoring. Measured from spawning to reaping (sum across stages); excludes staging Git/files, parsing saved output and scoring. Peak is largest `wait4` ru_maxrss in KiB over reviews and stages, not simultaneous whole-tree memory. Each cell below shows **cold / warm**. Times ms, p99 nearest rank over all 200 reviews per panel.

| Tool | H p99 | C p99 | H peak KiB | C peak KiB |
|---|---:|---:|---:|---:|
| bf30095 |39.747 / 43.026|43.146 / 40.717|16108 / 16300|16252 / 16328|
| **#228** |51.707 / 42.920|51.450 / 65.150|16952 / 17468|16980 / 17472|
| ty 1.5.0 |80.897 / 60.357|65.461 / 89.245|28108 / 27788|28204 / 27972|
| Pyright 1.1.414 |2410.914 / 2535.837|2396.003 / 2514.077|135260 / 135340|135332 / 135320|
| mypy 2.5.0 |4912.323 / 640.044|6062.260 / 618.685|92736 / 44680|92744 / 45056|
| Pyrefly 1.5.3 |410.338 / 268.348|290.764 / 343.089|42448 / 42480|45036 / 45216|
| basedpyright 1.40.3 |2908.096 / 3186.575|3167.486 / 3169.600|146524 / 146120|147728 / 146972|
| Zuban 0.11.2 |398.295 / 271.728|209.733 / 218.440|32552 / 32716|32724 / 32940|

## Strength of evidence

10,000 paired project bootstrap draws within each panel (seed 4704); point [95% percentile interval]. Positive exact/control differences favor candidate; negative resource differences favor candidate. Best external reselected by exactness then p99 on each draw; ty fastest among the accuracy leaders. All six rivals matched 100% controls. Full contrasts in [paired.csv](paired.csv).

| #228 minus comparator | H | C |
|---|---:|---:|
| Exact pp vs baseline |+89 [86, 92]|+97 [94, 100]|
| Controls pp vs baseline |+87 [82, 92]|+100 [100, 100]|
| Exact pp vs best |0 [0, 0]|0 [0, 0]|
| Controls pp vs best |0 [0, 0]|0 [0, 0]|
| Warm p99 ms vs baseline |−0.106 [−7.416, 18.226]|+24.433 [−3.458, 33.526]|
| Warm p99 ms vs best |−17.437 [−43.373, 1.935]|−24.096 [−108.579, 3.206]|
| Cold p99 ms vs best |−29.191 [−77.845, 24.365]|−14.011 [−69.241, −9.042]|
| Warm peak KiB vs best |−10320 [−10388, −9836]|−10500 [−10724, −9760]|

**Sensitivity.** The third slowest observation determines p99. In a [post hoc cross-check](tail.txt) the candidate was lower than the best rival in 9,427/10,000 H and 8,929/10,000 C warm draws, not all; these are not probabilities of superiority. If the before result were already available for free, ty after-only warm p99 was **38.004 / 35.677 ms** (H / C), faster than #228 by 4.916 [−6.252, 26.674] and 29.472 [6.031, 36.188] ms. Cold after-only ty also faster (43.925 / 39.185 ms). That sensitivity drops work; it does not replace the registered new-error review. Candidate uses more peak memory than baseline and its observed C warm p99 is higher than baseline's.

**Boundaries.** Purpose-selected direct explicit calls, simplified binding-preserving syntax, no package graph or real dependency environment, few files, many CLI startup costs. The seal tests unseen migrations, not random sampling. Shared host load, only ten projects per panel, no repeated attempts, and sparse tails limit timing inference. Resampling captures variation across these projects, not fresh hardware runs. Degenerate accuracy intervals reflect observed saturation, not certainty on unseen projects. These receipts don't establish general Python safety, whole-repository speed, a strict accuracy advantage over the best checkers, or a global record. The panels are spent.
