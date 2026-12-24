# Querying the edit index, not today's text

Training only. Is a query term, far too frequent across source files to be helpful, **edited** frequently? Which files change alongside those edits? Which query terms were once present but have disappeared? Do callers change in the same patch as a definition? Commit descriptions and the current source are both lossy summaries of earlier work. This study indexes changes to code words rather than their presence in source or subjects.

Use the Story pins, checks and report inputs, see STORY.md. No benchmark or blind inputs or tuning. At each parent use the same history walk as Currents, latest 2,000 non-root non-merge ancestors including base. Build per change and path sparse sets of words whose *counts* changed, added vs removed, based on blobs; skip large or binary pairs and newly added or deleted files for this evidence. Stop at 16 in-scope paths per commit. No raw patch export. Use the same ASCII identifier + camel split normalization for issues and edits. Measure project rarity by commits. Give separate treatment to headings, whole issues, direction, matches on either side of a co-edit and age. Include indirect evidence for a new path where none of these words change directly. Keep the 100 raw native slots distinct by file; explicitly measure opportunity outside this pool with top ten additional paths by change evidence. No forcing labels. No changes to the first two native paths. This first study measures realized improvements **inside** the native pool; no actual substitution from outside the pool.

Fix negative control and optimization: take the Currents feature vectors plus edit evidence and use binary log loss (LightGBM, 240 rounds, 15 leaves, .04 learning rate, min_data_in_leaf 35, l2=2, deterministic, seed 3840) on valid slots. Fit identical control excluding edit evidence. No project, language, word identity, or case IDs. Order all after two by raw log odds, native to break ties. One split as Lattice: fit 17 and compare on remaining 1,922 reports from 6 other training projects, including any no-hit observations. Require at least 5pp more complete at ten, more multi complete and a positive project balance vs native, and more complete and multi complete than both the control and prior Lattice (1196/225). This screen has been reused repeatedly. No result here is evidence of transfer. If passed, refit all 23, confirm ≥5pp more complete on **each** long report panel and more multi on each and improvement over control on each in CI before considering new projects. No follow-through on failure. No performance claim: requires full local Git history, not available in all scenarios.

## Replay

Python 3.11.2, NumPy 2.2.6, LightGBM 4.6.0 CPU. Story inputs as in CURRENTS.md. `python -B -m unittest test_deltas test_currents test_intent`. With all 23 pinned bare histories, native feature extractor and existing Currents arrays verified by `currents/screen.json`:

```sh
mkdir "$out"
export OPENBLAS_NUM_THREADS=1 OMP_NUM_THREADS=1 RAYON_NUM_THREADS=1 NATIVE=1
python -B deltas_data.py "$bare" "$extractor" "$out" {0..22}
python -B deltas_fit.py "$out" "$currents" "$out/screen.json"
```

Indices can be collected in parallel. Mosaic's input bounds apply on both sides: nonempty ≤256 KiB and ≤2,048 lines with no NUL. For each identifier count distinct same-token parts only once. The outside ordering is solely by `sum(direct_vote + .5 * joint_vote) / sqrt(valid_edits + 1)` with path ties, skipping all native candidates. No scoring measurements for empty slates other than counting them as misses. An initial training collection aborted before fitting: the Currents activity counter expected path sets rather than the new change mapping. The adapter now explicitly constructs sets and the fit requires bitwise equal numeric native features and labels to the prior collection.

## Screen verdict: reject

[Screen](deltas/screen.json): 1,189 complete on 1,922 vs 1,108 native (119 wins, 38 losses), **tied** subject-based control (19 wins, 19 losses). Multi-file complete 220/661 vs 191 native and 217 control. Neither +5pp nor an advantage over both reference systems. Among 19,092 paths offered outside the existing pool, only 44 targets across all reports. With perfect selection from the enlarged pool at most 30 additional reports now have all their targets available (1,586→1,616). No evidence yet that these extra options would be useful within a real ten-file budget. No further testing.
