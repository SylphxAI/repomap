# Open short-subject development panel

**Development only**. Independent public Git history, not training, a holdout,
or a benchmark. No benchmark inputs, searches, or model outputs for selection.
Owners must be unique and disjoint (case-insensitive) from `training.PINS`, open
`dev_localization.SCOPES`, `issue/manifest.jsonl`, and `python_dev/manifest.jsonl`.
Hand-picked established projects outside known SWE projects by prior knowledge;
no benchmark lists consulted, so cannot certify non-overlap with unknown sets.
Public GitHub metadata checked for canonical name, non-fork, creation before
2020 and the commit behind each fixed 2024 tag. Replay uses SHAs, not tags.

## Selection plan (fixed before reading candidate histories)

Try this order: libuv, ccache, go-task/task, Quartz.NET, mybatis-3, SQLDelight,
mathjs, FullCalendar, PHP-CS-Fixer, Sequel, dandavison/delta, Selenide, Koin;
reserves in order: JSqlParser, Coil, video.js, pixijs, RustAudio/rodio,
pressly/goose, SFML, libvips, livewire. Take the first 40 qualifying cases per
project (or all if fewer), in `training.groups` order, until at least 480 cases
and 10 owners. Require 20+ cases per project. During construction only, skip
unavailable/incomplete histories or trees failing collector limits; document
exclusions. No adapting subject rules or cherry-picking cases by hand. Replay
of the final list must fail on errors rather than substitute other projects.

Use `training.py` unchanged (see `INPUTS.md`): 750 first-parent records at depth
800; adjacent non-merge child, both dates in 2022–25 UTC. Windows of 16 before
additional filtering, base = parent of first candidate. Only keep whole cases
where **every** target's parent blob is present and identical at base. Context
can be stale; frequently edited files can be underrepresented. All regular
source blobs with the project's suffixes, including tests, examples and any
vendored/generated files. All in-scope content-changing `M` files are gold,
**including tests**; no rename detection, additions/deletions, mode-only or type
changes. Keep pure insertions (empty old-side range list), single and multi-file
changes, test-only or mixed. Require 80+ lookup files; reject unsafe paths.

Keep the original Git `%s` verbatim. Require 20–100 printable characters, no
leading dash, at least four ASCII word runs of two or more letters, and at least
two distinct non-generic words of length three or more. Reject explicit source
filenames, sensitive/security topics, URLs, email/mentions, commit hashes,
merge/revert, release, dependency churn, WIP and other stock messages by fixed
heuristics (`subject_dev.py`). Dedupe within each project ignoring case, spacing
and issue numbers. These rules favor English and do not guarantee query quality.
Subjects are retrospective and can still name symbols or describe solutions;
modified files are proxy labels, not a relevance judgment.

## Fixed panel and collection checks

Full commit IDs and case-sensitive suffixes in `subject_dev.PINS`. The three
exclusions for fewer than 20 cases were mybatis-3 (3, `mybatis-3.5.17`), delta
(6, `0.18.2`) and Koin (14, `4.0.0`). Stopped after video.js.

| GitHub project | Tag | Snapshots | Cases |
|---|---|---:|---:|
| libuv/libuv | v1.49.2 | 6 | 40 |
| ccache/ccache | v4.10.2 | 10 | 40 |
| go-task/task | v3.40.0 | 12 | 40 |
| quartznet/quartznet | v3.13.1 | 7 | 34 |
| sqldelight/sqldelight | 2.0.2 | 6 | 40 |
| josdejong/mathjs | v14.0.0 | 11 | 40 |
| fullcalendar/fullcalendar | v6.1.15 | 7 | 40 |
| PHP-CS-Fixer/PHP-CS-Fixer | v3.64.0 | 8 | 40 |
| jeremyevans/sequel | 5.86.0 | 7 | 40 |
| selenide/selenide | v7.5.0 | 6 | 40 |
| JSQLParser/JSqlParser | jsqlparser-5.0 | 12 | 40 |
| coil-kt/coil | 3.0.0 | 8 | 40 |
| videojs/video.js | v8.17.3 | 9 | 40 |

**109 snapshots, 514 cases** (222 single-file, 292 multi-file; 1,589 file
labels; 439 subjects with at least one old-side interval). Median subject
length 54 characters. No target basename found in its corresponding subject
(case-insensitive). File counts 83–1,167, median 525. As a diagnostic only,
test/spec-like paths occurred in every snapshot and 257 cases' gold (71 only
such paths), matching `(?:^|[/._-])(?:tests?|specs?|testing)(?:[/._-]|$)|(?:tests?|spec)\.[a-z]+$`
case-insensitively. This heuristic never affects inclusion. Keep projects
together in any downstream split: cases share snapshots and related history.

## Replay

From `validation/train` on Linux with Python 3.11.2, Git 2.39.5 and direct
public GitHub HTTPS access (no credentials or API required):

```sh
python3 -B -m unittest test_subject_dev  # offline
python3 -B subject_dev.py               # fetch into private temporary bare repos
```

`subject_dev.samples(scratch)` takes a private scratch `Path` and streams
`(repo, base_sha, {path: bytes}, [(subject, {path: [(first, last), ...]})])`
as in `training.samples`. Intervals are 1-based inclusive old lines. Same
isolated Git configuration and snapshot caps; no checkout, hooks, external
diffs, textconv or submodules. Never execute, print, commit or publish the raw
data. Abort and discard partial output on errors. The CLI additionally checks
the ordered SHA-256 over `[repo, base, cases]` as in `INPUTS.md`; pins and base
SHAs identify the lookup trees. Git version can affect hunk boundaries.
Verified output (snapshots, cases, multi-file, max files, max bytes, SHA-256):

```text
109 514 292 1167 10248669 6fab281cb39fa403444dc114e55a6995fb6f3c11f31c8f2c98f3fbb3f5e3cc6d
```

## Experiment (pre-run)

Hypothesis: for task-like short subjects, tests are often useful outputs, not
just inputs. A small choice model trained on inclusive labels can recover
many more complete file sets from the search shortlist. Independent of file
rank, names resolved to definitions, callers and providers could help
disambiguate mentions, especially when several names share a neighborhood.

`short.py` compares first occurrences from 100 unmodified search hits with
`transfer.py` fit on 1,441 history samples, without source re-reading views
(plain), and the same plus 8 sparse symbol-neighborhood features from
`src/ownership.rs` in square root and peak-relative form (graph). Both use the
same top candidates, including their snippet and graph statistics. Neither
can rescue a target not among those candidates. The harness still computes
line features, discarded here. Not a product or performance measurement.

Primary All@10 (all gold paths inside first ten distinct files); track multi,
top-one, reciprocal rank of first relevant path in the full list and direction
per repository too. `ceiling` measures full shortlist containment ignoring the
budget; cases needing >10 files remain failures. Evaluate 5 whole-repository
folds over training; then transfer both fits to the open development panel
above. Also score the old 82 short DEV subjects as a negative control for label
shift: tests in context but no reward for selecting one. **Not** an issue report
evaluation. No switching approaches based on repository, language, or labels.
A gain only on test-inclusive projects cannot justify changing default search.
Reproduce with manual `bench.yml` on this branch. No raw cases exported.
