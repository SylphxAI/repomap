# Constellation history inputs — training only

`constellation_inputs.samples(cache: Path, pins=training.PINS)` yields
`(repo, base_sha, files, cases)` in pin order, oldest first within a pin.
`files` maps relative paths to unchanged source bytes, and `cases` is a
nonempty list of `(subject, tuple_of_paths)` pairs, not line ranges.
Use private scratch, only explicitly approved **training** pins, and consume
one group at a time. Pin syntax is checked; provenance and owner separation
are the caller's responsibility. Do not execute, publish or log upstream
subjects, names or content. Discard partial results on error.

## Population

- Fresh temporary bare repo per pin, one HTTPS fetch of an immutable SHA at
  depth 6,501. All Git operations use `training.git` (see `INPUTS.md`). No
  checkout, submodule traversal, external diff, textconv or lazy fetch. A
  shallow fetch can include side branches and non-source blobs, so disk and
  network costs depend on the project, not just first-parent length.
- At most 6,500 first-parent edges ending at each pin. Root and shallow
  boundary supply context only. Include merges relative to parent one;
  never walk their side histories as separate examples. No timestamp cutoff.
- Use Git `%s` verbatim, 1–500 printable characters, nonblank, no leading
  dash, `@` or `://`. Reject undecodable subjects and matches to
  `training.EXCLUDED` or `python_dev.panel.SENSITIVE` (regex only, no panel
  inputs read). Filters are heuristic, not a privacy guarantee. No
  deduplication: merge subjects can be generic, and names may give away
  answers. These are noisy change labels, not issue reports.
- All regular blobs with the configured case-sensitive suffixes, including
  tests, examples and any generated or vendored sources, are in scope. Gold
  includes **all** in-scope regular-to-regular `M` paths whose blob changed,
  in Git raw diff order, without rename detection. Ignore adds, deletes,
  type and mode-only changes. Reject the whole case unless 2–10 targets
  remain and none of their old blobs contains a NUL. No after-image bytes
  are returned for a change.
- Start with the first eligible candidate's parent. Reuse that ancestor for
  up to 128 consecutive first-parent edges, including skipped commits. Every
  target must exist with its **exact** first-parent blob ID. On drift, drop
  the entire candidate in the first eight edges; thereafter start a new
  group at the candidate's parent. Expiry always starts a new group at the
  next candidate. This bounds indexing work but undersamples rapid repeat
  edits. Non-target context can lag by up to 127 edges. No future context.

## Resources and verification

Read 128 raw diff records (commits) at a time. Preflight each snapshot at
10,000 files / 50,000,000 bytes before reading blob contents, batch-read only
new IDs, and evict IDs absent from the next tree. Unsafe source paths, missing
objects and oversize snapshots fail the run. The bounds are on source bytes
and records, not Git's process memory or stdout for a pathological tree or
individual diff. Temporary storage is reclaimed on exhaustion or close.

From `validation/train`, `python3 -B -m unittest -v test_constellation_inputs`
uses only synthetic local Git objects. An aggregate-only input check on
`training.PINS` indices 0, 10 and 12 yielded respectively 428, 3,165 and 829
cases in 152, 446 and 490 groups (4,422 cases in 1,088 groups). This is not a
product benchmark or a measured total for the full training collection.
