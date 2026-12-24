# Git-subject rankers

Use **only** independent Git-subject data and synthetic fixtures, never benchmark
inputs. From here with Python 3.11:

```sh
uv venv --python 3.11 /tmp/t3840-learn-venv
. /tmp/t3840-learn-venv/bin/activate
uv pip install -r requirements.txt
python -B -m unittest -v test_learn
python learn.py /tmp/train.jsonl.gz /tmp/model.json
python learn.py --test /tmp/dev.jsonl.gz /tmp/model.json
```

Each gzip JSONL row has `repo`, `gold` (path → list of 1-based inclusive old-side
`[start,end]` pairs; `[]` for insertion), and `files` (up to 100 deduplicated
`{path,x,lines}` in original rank order). Supply `{start,end,x}` line candidates
for the original first ten files. Both `x` maps must contain only generic,
pre-label numeric evidence with fixed feature names: **no identities, path
literals, hashes or label-derived values**. Absent features are zero; unknown
ones at prediction are ignored. Repo is used only for grouping; paths only for
matching labels. Keep inputs, outputs and generated models outside git.

Training reports pooled out-of-fold rates on stdout, then saves a model fitted
on all training queries. Up to five folds hold out whole repositories; feature
selection, scaling and fitting are local to the other folds. At least two repos
are required. `--test` only evaluates the supplied model, even on one repo. It
is the caller's responsibility to keep development data independent.

## Model v1

Both models minimize grouped softmax cross-entropy plus `10/2 * ||w||²` on
columns divided by max(population standard deviation, 0.25). Each group gives
uniform target mass to its best candidates; constant-label groups carry no
ranking information and are skipped. For files the positives are **all** gold
candidates, including insertions. For spans in each changed file, positives are
exact matches if available, otherwise overlaps. No random sampling or learned
intercept. With no informative groups only the fixed prior remains.

Weights in JSON already incorporate scaling. For either model let `E` be the
sum over `signed_log1p` entries of weight × `sign(x) * ln(1 + abs(x))`.
For 1-based original position `r` in the relevant list:

- File score: `E - (1 + neg_log_rank) * ln(r) + reciprocal_rank / r`. The
  implicit 1 preserves an inverse-rank prior. Raw file `x.rank` is redundant.
- Span score: `z = E + log_width * ln(end-start+1) + reciprocal_rank / r`.
  Rank all supplied spans by `file_score + z - logsumexp(z within file)`.
  Never feed span results back into file order. Sort descending, stable on
  input file order for file ties and learned file then input span order for
  span ties.

## Diagnostics

- `queries` excludes empty gold maps (counted separately). `all@k` requires
  every changed path in the first k files. MRR uses the first changed path,
  or zero when absent. `multi_*` restricts to queries with ≥2 changed paths.
  The baseline is the original order. Ceiling uses the entire supplied pool;
  `all@k` ceiling additionally requires at most k gold files.
- `span_queries` requires at least one old-side interval, including queries
  with no supplied matching candidates. `exact@10` and `overlap@10` count
  queries where any of the first ten learned spans equals a gold interval or
  shares at least one line with it, respectively, on the same path. Ceiling
  checks all supplied spans. No baseline spans are assumed. Empty denominators
  produce JSON `null`.
