# Predict edit paths by directory decisions

**Training screen only.** Prior experiments treated different locations as exchangeable files or as neighbors of the first few hits. Instead train a generative distribution over paths in the compressed directory trie of native results. At every branching point, compare the supporting files inside each alternative. No path-specific parameters. The per-leaf likelihood is the product of those normalized choices. Competes with a flat distribution trained with identical features and updates. Hypothesis: assign mass to subtrees without letting a large folder dominate just because it has many files, and share evidence across related hits even if none ranked high initially.

Use [Lattice](LATTICE.md) inputs, constraints and native order with a new checked traversal on the same Story parent snapshots; only topology joins, not names or query identities. Compress unary edges. Each child receives max and mean pooled embeddings over all its leaves, log leaf count and a file bit. Use shared MLP scores of children, softmax among siblings only. Lattice joint encoder. Optimize mean negative log likelihood of recovered positive paths per query plus half the same hardest positive race as Lattice. No missing-label imputation. Control same computation but one flat root. Protect first two native as in Lattice, fill by descending probability, stable ties. Seed 3840, AdamW .002, ten epochs, 32 slates per step, no checkpoint selection. No publication of case data.

Same reused 17/6 project split, **not** a new test. Require ≥5pp more complete at ten, more multi complete and positive project balance vs native; more complete and multi than flat and the original Lattice. One screen only. Do not retry or select control on failure. Only if passed, freeze refit all 23, confirm ≥5pp and more multi on **each** long open report set in CI vs native, and outscore flat on both measures there. Report history-subject shift. Not a speed claim or deployment decision. No other data.

## Replay

Python and native inputs as in [Lattice](LATTICE.md), `$slates` its data directory, `$ref` the checked Currents feature arrays. As before, check the label order and widths, assume native deterministic order within labels. New private arrays: parents of leaves in slate order, then parents of internal nodes. Exclusive output directory. Capture can split by project. CPU PyTorch deterministic algorithms, four threads. Child score MLP 194→32→1, ReLU and .1 dropout; node pooling on 96-feature post-message embeddings. Flat control uses identical scoring network; every child a single leaf. Standardize on training only. Confirm probabilities total one per nonempty query; no filtering absent files or empty retrievals for the complete metric.

```sh
export OPENBLAS_NUM_THREADS=1 OMP_NUM_THREADS=1
python -B -m unittest test_descent test_lattice
mkdir "$out"
NATIVE=1 python -B descent_data.py "$bare" "$extractor" "$ref" "$out" {0..22}
python -B descent_fit.py "$out" "$slates" "$out/screen.json"
```

## Result — stop

[Counts and fingerprints](descent/screen.json), frozen f069140, code aa07990. Of 1,922 reports, 1,187 complete vs 1,108 native (143 gains, 64 regressions) and 1,196 flat. Multi 216 vs 191 native and 222 flat of 661. More than native in five projects but more than flat in none. The directory factorization neither improved on flat scoring nor met the absolute gate. No DEV or benchmark follow-up.
