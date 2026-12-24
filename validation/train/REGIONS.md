# Conditional edit locations (offline only)

The experiment asks whether to replace a retrieved region with one line, **not**
which files to retrieve. Use the existing Python 3.11 environment with
`requirements.txt`, and set `OPENBLAS_NUM_THREADS=1`. Synthetic check:

```sh
python -B -m unittest -v test_regions
```

```python
features = regions.capture(query, files, row)
# Collect pairs from independent open training reports only:
samples.append((features, row['gold']))
model = regions.fit(samples)  # once after collecting training pairs
# On a disjoint open evaluation query, no labels passed to prediction:
hits = regions.predict(model, regions.capture(query, files, row))
```

`capture` reads only the first ten `row['raw']` hits and the corresponding
pre-fix source bytes. It ignores `positions`, file features and `lines`.
No I/O, parser execution, repository identity or cross-query state. The result
is a JSON-ready list of `[path, start, end, packed]` records, **not** a public
artifact. Retain in memory only. Do not log paths, source, reports or labels.
`fit` takes `(features, gold)` pairs with `gold` a map from relative paths
to lists of inclusive 1-based old-side hunk intervals; `[]` supplies no
supervision. Its JSON-ready coefficients and singleton prior contain no names.
`predict` returns up to ten `{path, start, end}` dictionaries.

## Design

* Estimate location **conditional on the raw hit overlapping an edit**. Every
  physical line in an eligible region participates, even blanks and lines
  outside old proposal lists. Split on LF, scan 192 bytes per line and the
  first 16,384 query characters. Use identifier wholes and snake/camel parts,
  title/backtick evidence, weighted query matches rare within the region,
  nearby independent terms, copied text, position and syntax cues. Pack 29
  generic nonnegative features per line, rounded to 1/32 in uint8 then Base64.
  At most 10 × 1,024 lines, under 397 KiB of packed text plus paths and
  coordinates. Singletons and larger regions pass through; skip missing or
  out-of-bounds hits. No padding beyond raw boundaries.
* For each overlapping training hit, distribute an interval's unit mass
  uniformly over intersecting lines. Double singleton weight, normalize per
  hit and give each informative task unit total weight. Fit conditional
  softmax cross-entropy plus `6 * ||w||²` on features scaled by population
  standard deviation floored at 0.35. Estimate the unweighted singleton
  fraction within hits with the same task balance and Beta(2,2) smoothing.
  With no informative groups, predict unchanged raw hits.
* Initialize one slot per valid raw hit. In raw order, compare keeping its
  entire interval with taking a point. For conditional line mass `p`, singleton
  fraction `s` and lines `U` uncovered by other current slots, point utility
  is `s p[i] + 0.15 p[i] 1[i in U]` (never duplicate an existing point);
  keeping scores `0.15 sum(p[U])`. This is a fixed utility trade-off, not a
  guarantee: multiline overlap is approximated by covered line mass; the
  singleton-weighted distribution is not calibrated for absolute edit odds.
  Multi-line exact matches are possible only with retained raw regions.
* Deduplicate identical outputs stably. For spare slots, rank additional
  points and restoring original coverage by the same marginal utility divided
  by square root of raw rank, using the best score per interval. This last
  ranking is one pass, so overlapping extras may share credit. Distinct paths
  always retain first-occurrence order; extras never introduce another file.

No benchmark or external-task measurement here. Compare exact and overlap
(any, all, interval counts), predicted line count, and multi-file subsets
against raw on identical tasks. Keep evaluation labels outside training and
avoid tuning on those results. Runtime limits are design targets, not measured
claims about external inputs.
