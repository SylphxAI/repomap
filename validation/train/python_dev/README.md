# Open Python development reports

**Development only**, not a holdout or benchmark. 182 different public issues,
fixes and exact parent trees across 12 Python projects. The hand-picked project
allowlist in `panel.ROOTS` has no owner in `training.PINS`, `issue/manifest.jsonl`
or open `dev_localization.SCOPES`. Known SWE projects were excluded from this
panel by prior knowledge. No benchmark or holdout lists, cases, labels or scores
used. Cannot rule out projects or reports independently included in unknown
benchmark variants. The sample is deliberately uneven; report by project and
keep projects together when splitting. Six parents are themselves fixes of
other reports within their project; this is normal chronological reuse.

## Replay

From `validation/train` with Python 3.11+, Git (collected with 2.39.5), direct
public GitHub HTTPS access and `gh` GraphQL read access:

```sh
python3 -B -m unittest -v python_dev.test_panel  # synthetic; no network
python3 -B - <<'PY'
from pathlib import Path
from statistics import median
from tempfile import TemporaryDirectory
from python_dev.panel import samples
sizes = []
multi = 0
try:
    with TemporaryDirectory() as tmp:
        for repo, base, files, cases, directory in samples(Path(tmp)):
            (q, gold), = cases
            assert q and gold and gold.keys() <= files.keys()
            sizes.append(len(files))
            multi += len(gold) > 1
    assert len(sizes) == 182
except Exception:
    raise SystemExit('replay failed; discard partial outputs') from None
print(len(sizes), multi, min(sizes), median(sizes), max(sizes))
PY
```

Verified replay: **182 cases, 40 multi-file**, 180–1,124 Python files per tree
(median 415).

As for `issue.reports.samples`, the temporary bare repository is only valid
until iteration resumes. No checkout or execution of target code. Do not log,
persist or publish raw queries, paths, source, API responses or exceptions.
The manifest contains only identifiers, timestamps and hashes. SHA-256 covers
its exact bytes, each UTF-8 `title + '\n\n' + body`, and each regenerated label
map (`json.dumps(..., sort_keys=True)`). Missing, changed or inaccessible
inputs fail replay; do not silently substitute cases. No product benchmarks
are run by this loader.

## Selection

* Per public non-fork, pin a default branch SHA and fetch depth 6,000 with
  `training.git`. `collect` scans up to 500 distinct local issue references in
  non-merge history, stopping at 40 accepted per project, one per parent. A
  single closing reference (`fix`, `fixes`, `fixed`, `close[s/d]`,
  `resolve[s/d]` followed by `#N`, optional colon) links the issue. The pinned
  manifest, not rediscovery from a moving branch, defines membership.
* `issue.reports` reads only closed GitHub Issues by non-bot-like User accounts;
  no PR bodies, comments or discussion. Require creation, last edit if present
  and latest title rename **strictly before** both Git author and committer
  dates. Apply its prose and leakage checks plus additional filters for `.py`,
  PR mentions, sensitive topics and personal data indicators. These heuristic
  checks can miss unusual wording, implicit hints or unrecorded edits.
* `files` contains **all** regular `.py` blobs from the exact fix parent,
  unmodified, including empty files, tests, fixtures and other distractors.
  At least 180 files and 70 production-path candidates; `training.snapshot`
  enforces upper bounds. The fix is only used for metadata and labels.
* `gold` uses `issue.reports.gold`: 1–6 in-scope modified nonempty UTF-8
  files with old lines, excluding tests, vendored/generated files and similar
  nonproduction content. Reject the entire example if any proposed target
  fails package-root, path or additional generated/test-content checks. Ranges
  are one-based inclusive old-side Git `-U0` intervals; insertions provide no
  labels. Changes outside scope need not be Python. There is no test execution
  or proof of causality: references may be imprecise, and labels may include
  incidental edits. Filters and Git/GitHub timestamps are not guarantees.

## First transfer

Freeze both estimators and features at `fad074a`, model from 51542324247
(`bc67ecd`). Primary All@10 (all production file labels), including paired
wins/losses. Check multi and top-one, MRR and candidate ceiling. Independently
compare intervals with unchanged file ranking on any/all exact and overlap.
Run in bench.yml on all 182; no adaptation, selection or use of these inputs in
fitting. This tests transfer from a filtered, three-language training mix to
Python with tests and distractors. Not an estimate for Verified or Study D+.
