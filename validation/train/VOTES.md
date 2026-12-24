# Downweight redundant term evidence

Training-only mechanism check. Is a report with many manifestations of the same clue overconfident in the files sharing that clue? Learn to pool lexical observations over independent file-match directions rather than query terms. No new retrieval. No access to benchmark or blind labels.

Use the numeric Lattice captures verified against `lattice/screen.json`, exactly the same architecture, match mask (static OR history), data, split, readout, training and seed. Per report form a bit column per term over the valid hits. Empty columns get zero weight. For nonempty column i set `w_i = 1 / sum_j cos(i,j)^2`. Identical columns otherwise isolated collectively get one vote before rescaling. Normalize to the number of nonempty columns. Multiply compared states before the **sum**, not the max. Negative control: identical but rotate weights within each floor(log2(file frequency)) group by ceil(group size/2), in original column order. Compare against original Lattice and native as well. High redundancy = at least one match and effective votes (sum of unscaled weights) ≤ half the number of matched terms.

Require ≥1224/1922 complete and >229/661 multi complete, positive project balance vs native, and more complete and multi than both neural controls. Paired All@10 net gain over original Lattice in percentage points must be greater in high redundancy than in other reports. All empty slates are misses and low redundancy. No retries. This is a repeatedly used engineering split, not evidence of generalization. Only if passed, freeze refits and verify ≥5pp more complete, more multi complete vs native, and an advantage over both neural controls on each open long-report development panel in CI; report subject shift. Stop on failure.

## Replay

Python runtime, hashes and input generation per [Lattice](LATTICE.md). From this directory `python -B -m unittest test_votes test_lattice; mkdir votes; OPENBLAS_NUM_THREADS=1 OMP_NUM_THREADS=4 python -B votes_fit.py "$slates" votes/screen.json` with the Lattice directory of 23 numeric captures. Four Torch threads. `joint` = redundancy-weighted, `original` = unchanged Lattice. Wins/losses compare joint to the indicated method. High/low wins/losses are against original.

## Screen verdict: reject

[Screen](votes/screen.json): 1,196 complete, 230 multi complete. Against unweighted Lattice, 32 wins and 32 losses in 1,922 cases. Against frequency-matched permutation, 35 wins and 34 losses. Net three wins on the 1,670 high-redundancy reports and three losses on 252 others vs original: right direction but no overall gain. Multi hits above both comparators (225 and 229 of 661) without the primary gain don't qualify. No further evaluation.
