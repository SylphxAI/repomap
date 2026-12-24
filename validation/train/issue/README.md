# Public issue inputs — open training only

472 distinct reports, fixes and parent snapshots in 17 public C#, Go and Rust
repositories. Not evaluation data. This is a fixed convenience sample, not a
representative survey. Repository selection excluded the owners in training.PINS,
dev_localization.SCOPES and known SWE-bench projects/owners by prior knowledge.
No benchmark lists, labels, panels or measurements were used for selection;
this cannot rule out overlap with unknown benchmark variants.

From `validation/train`, import `samples` from `issue.reports` and iterate
`samples(scratch_path)` with Python 3.11+, Git and authenticated `gh` GraphQL
access. Each record is `(repo, base, files, [(query, gold)])` compatible with
`run.capture`; no runner changes. Read only the pinned public repos. Never log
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
