# Do reproductions point to the tests for a behavior?

A bug report can be a better match for the *consumer* than for the implementation: e.g. an expression inside an assertion rather than code manipulating a private field. Look up similar examples in tests and attribute them to the production code that changes when those tests change. No dynamic execution. Unlike title or diff retrieval, this does not need the **report** to match any historical commit or edit. It uses the parent snapshot's tests as the bridge.

## Opportunity screen — training only

First test whether that bridge can even reach enough of the missing production paths. Use the same 1,922 reports from the six development projects of [Lattice](LATTICE.md), exact parent and story checksums. No fitting and no evaluation on any blind, DEV or benchmark panel. Re-extract native slates and verify against Currents. No label access until after inference. Count empty retrievals. No reporting names, code, queries, matches or per-task observations.

* Split test files in the exact snapshot (Tissue path classifier, skip NUL and over 256 KiB) into 12-line windows, stride six. Use **examples**, not test names alone: require a call or assertion. Index words, call names, dotted members, and consecutive identifier pairs in a line. Query on the same features in up to 12kB of report, weighting first line twice, calls and members twice. Sum smoothed log inverse passage frequency, square and divide by (unique passage features + 20); take the strongest passage per test, best 20 tests. Break ties by path. Cache only unchanged blobs.
* Use Currents ancestor constraints (through and including the exact parent only). For each test path, attribute its passage score to each non-test path in proportion to cochanges normalized by the geometric mean of the two edit counts with +1 smoothing. Weight a joint event inversely by number of non-tests changed. Rank by summed vote, ties by path. Include files **outside** the initial retrieval. Label-free ablation: same co-edit attribution from top tests based only on vocabulary in their paths, using IDF over all test paths. No name-to-production lookup or votes for tests.
* Count cases where even a perfect selector with ten slots could use the top 2, 5 or 10 new suggestions beyond native top ten to cover every target. Compare to the path-only ablation and next native results, report multi separately. Also count hits made possible beyond the entire native pool. **These are ceilings, not gains.** Report a fixed, deliberately simple swap policy (replace the last two native files by the first two new choices, or fewer if not available; never remove one of the first three). No selecting a variant based on the results.

No deeper study unless the five-offer ceiling adds ≥10pp complete over native and beats both ablations in incremental complete and multi; plus positive complete wins net of losses with fixed policy. On success, require subsequent model and ablation comparison on all six training projects and both open report panels with ≥5pp realized complete gains vs native, and more complete and multi than all controls on each panel, before any claim or further evaluation. No retest on failure. This signal would require local Git history, and its relevance to snapshots without tests would be nil.

## Replay

Python 3.11.2, setup and reference matrices (`$ref`) from [Currents](CURRENTS.md), 8500-deep bare source mirrors as in [Lattice](LATTICE.md). Test paths follow `tissue.TEST` and path vocabulary uses `expanded` on full names. Skip binary or oversize test **contents** only. Windows stop at EOF, possibly short. Calls, assertion prefix words and identifier pairs are identified on each line. Terms distinguish calls from members, plain tokens and adjacent pairs. Both retrievals use `log((N+1)/(df+0.5))`. Direct matching includes tokens split on case boundaries. Git subject is used only for the existing exclusion filter, not matching. Re-capture checks complete native design and pair matrices plus the vector of labels in rank order, with aggregate and input guards. No trained weights.

```sh
export OPENBLAS_NUM_THREADS=1 OMP_NUM_THREADS=1 RAYON_NUM_THREADS=1
python -B -m unittest test_witnesses
mkdir "$out"
NATIVE=1 python -B witnesses_data.py "$out" --bare "$bare" --binary "$extractor" --ref "$ref" --indices 1 5 9 13 17 21
python -B witnesses_data.py "$out" >screen.json
```

Can shard by index. `_any` = any fresh offers; `_extra` = additional complete cases if allowed perfect selection among native top 10 and k offers, `_beyond` = subset thereof where at least one target is outside the entire native pool. `_swap` = realized complete with two swaps (or fewer if not available or filling vacant places). `_won`, `_lost` are paired vs native. `pool` means all targets present among distinct paths in 100 raw native results; `next` uses the next distinct native paths after the first ten.

## Screen verdict: reject

[Counts](witnesses/screen.json), six training projects, 1,922 reports. Five offers from examples enable at most 62 additional completions vs 72 from test paths and 117 from the next native choices. On the 661 multi cases those counts are 25, 32, 54. Swaps with examples lose 69 complete and win 24 (net −45); on multi lose 33 and win 9. Both the opportunity and fixed-policy tests failed. No DEV or benchmark follow-up.
