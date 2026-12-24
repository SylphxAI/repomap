# Public issue inputs — open training only

472 distinct reports, fixes and parent snapshots in 17 public C#, Go and Rust
repositories. Not evaluation data. This is a fixed convenience sample, not a
representative survey. Repository selection excluded the owners in training.PINS,
dev_localization.SCOPES and known SWE-bench projects/owners by prior knowledge.
No benchmark lists, labels, panels or measurements were used for selection;
this cannot rule out overlap with unknown benchmark variants.

From `validation/train`, import `samples` from `issue.reports` and iterate
`samples(scratch_path)` with Python 3.11+, Git and authenticated `gh` GraphQL
access. Each record is `(repo, base, files, [(query, gold)], directory)`;
the directory is valid only until iteration resumes. Read only the pinned public repos. Never log
or persist raw queries, source bytes or API responses; treat all as untrusted.
The manifest SHA-256 is checked in the loader. No issue cache. Unavailable
history or changed inputs fail replay; discard partial outputs on error.

- `pin` anchors a no-tags depth-6000 Git fetch. Discovery (`collect`) scanned
  up to 320 distinct references per project, capped at 65 accepted candidates,
  then additional snapshot/path filters and parent deduplication were applied.
  The committed manifest, not rediscovery order or current HEAD, defines membership.
- Single-parent commits with one local `Fixes #N` match (case-insensitive,
  colon also accepted). Only closed public GitHub Issues with User authors;
  exclude bot-like names, PRs, short/template-only prose by heuristic, sensitive
  topics and explicit source filename suffixes (.go/.rs/.cs), GitHub blob/PR/
  commit links and full hashes. No comments. `sha256` commits the exact UTF-8
  title + two LF + body. `opened` and `cutoff` are epoch seconds; creation,
  last edit if present and latest title rename must precede the earlier of
  author and committer timestamps. These are GitHub and Git metadata, not proof
  against backdating, unrecorded edits, automation or implicit hints.
- Only `base`, the exact fix parent, supplies source bytes. Regular tracked
  single-language UTF-8 text files up to 1 MiB, at least 90 per snapshot;
  heuristic exclusions for generated, test, example and vendored material.
  `gold` is 1–6 in-scope modified paths with one-based inclusive old-side
  zero-context Git diff ranges. Reject in-scope file additions/deletions,
  renames, binary/generated targets or any target lacking old lines; insertion
  hunks supply no labels. Other languages and excluded paths do not count.
  The fix is only used to verify labels and metadata. No target code execution.
  Labels may include incidental edits; no tests establish causality. Filters
  can miss unusual naming, generated files or oblique references. Public access
  does not imply redistribution rights. No raw reports or source in the manifest.

## History ablation

Repeat the same protocol as b0e8913 and compare with its archived aggregate
in results/51535963062. Sole new signal: up to 250 non-merge, non-root
commits reachable from each exact pre-fix base. No HEAD, later fix, log text,
author or wall clock. Add regular-file touches/recency and affinity to the
first five files, plus direct affinity to each anchor. See history.py. No
co-change from batches over 64 files. Training checkout depth unchanged;
DEV fetch depth 350 for this experiment only. Exclude shallow roots as well;
features are conditional on information available in each shallow DAG.
Primary: every gold file within ten paths on open DEV reports. Check
whole-project folds, multi-file subset, top-one, MRR and subjects as well.
No blind evaluation or product change on a small or inconsistent effect.

## Query views and interval transfer

Two independent estimators sharing the 472 training captures; no history
features (as in `b0e8913`). `VIEWS.md`: add candidate source features to
`transfer.py`, saturating and comparing with the strongest observed evidence
for each view. Primary every path in ten on 82 open DEV issue reports. Check
whole-project folds, multi-file, top-one, MRR and subjects as before.
`REGIONS.md`: independently keep original file ranking and select exact points
versus full spans on ten raw hits. Primary any exact on open DEV reports with
at least one old-side interval. Check any overlap, multi, all old intervals,
slots and predicted widths, as well as subject and held-out project folds.
Multi counts tasks with multiple changed files, not necessarily multiple
files with replaced lines. These are separate comparisons, **not** an estimate
of a combined ranker. Do not promote marginal or inconsistent effects.

## Local semantic counterfactual

Compare with `fad074a` on identical releases and snapshots. Treat the first
64 WordPieces of the report as a question and each candidate path, symbol
and excerpt (up to 128 document tokens) as a potential answer. Use the
frozen Apache-2.0 MS MARCO MiniLM L6 v2 quantized model listed in bench.yml,
validated by SHA-256 before offline use. It was trained for passage search,
not localization; public language pretraining overlap unknown. No executable
model repo, remote inference or product dependency. Add its bounded logit,
margin and percentile to transfer.py. Keep query views and unchanged region
estimator; regions are independent and do **not** use these new features.
Primary All@10 on open DEV reports; check held-out projects, multi, subjects,
top-one, MRR and added CPU cost (tokenization and inference excluding model
load). No tuning or promotion based on marginal or inconsistent effects.
