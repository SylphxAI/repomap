# D+ November: retired validation panel

**No gain on file localization.** Across 24 repositories with distinct owners
and 16 primary languages, the two releases tied on every change for All@10.
Nine changes had only insertions in the target files; neither arm had errors.
This was a standalone blinded study, not a CI benchmark.

| Outcome | Prior `f1ae924` | Candidate `c8bd05b` | Candidate W/T/L | Paired 95% CI (pp) |
| --- | ---: | ---: | ---: | ---: |
| All@10 | 73/120 | 73/120 | 0/120/0 | [0, 0] |
| Multi@10 | 32/72 | 32/72 | 0/72/0 | [0, 0] |
| Old-line overlap, raw top 10 | 48/120 | 47/120 | 0/119/1 | [-2.50, 0] |
| Exact old range, raw top 10 | 4/120 | 2/120 | 0/118/2 | [-4.17, 0] |

Mean nDCG was 0.6354 in both arms. Line metrics declined in this sample;
all intervals include zero. Neither superiority nor population equivalence
follows. Recent small projects and commit subjects are proxies, not a sample
of developer searches. See [protocol](PROTOCOL.md) for sampling, exclusions,
scoring and limitations, [retirement](RETIRED.md) for custody and checksums,
and `aggregate.json` for all outcomes and descriptive timings. The seal
(`0554df1`) predates search; pins were published only after retirement
(`af6ffad`). Do not use this sample for new blind claims.

## Offline scoring

From `validation/fresh` on this branch, using only the Python standard library:

```sh
python3 -B verify.py
python3 -B score.py results.jsonl
```

The first command checks the published checksums, seal, opaque observations
and byte-identical recomputation of the aggregate (including 10,000 bootstrap
draws). The second prints the report. File IDs are local to a case. Only the
first target trial counts; the other two are recorded for reproducibility.

## Reproduce from Git pins (optional, after retirement only)

Use a clean trusted clone with both full product commits from `PROTOCOL.md`
available locally. Tested on x86-64 Linux with `/proc`, Python 3.11.2, Git
2.39.5, rustc and Cargo 1.100.1, cached Cargo dependencies for both lockfiles,
and a prepopulated model cache. Set `XDG_CACHE_HOME` to its absolute root;
if not populated, use the trusted product's `repomap model` command there
before comparison. The model and vocabulary must match `SEAL.json`.

Run from `validation/fresh` in a private, disposable workspace. Use fresh
output directories. Do **not** rerun `collect.py`; the historical discovery
frame is not replayable. Pin retrieval needs HTTPS access to GitHub. It fails
closed on redirects, unavailable objects or digest mismatches. Never check out,
run or publish the fetched repositories, temporary inputs or upstream logs.

```sh
set -eu
umask 077
mkdir -p target
CARGO_BUILD_JOBS=8 bash rebuild.sh
python3 -B replay.py target/restored
python3 -B compare.py target/restored target/rebuilt/prior target/rebuilt/candidate \
  "$XDG_CACHE_HOME" target/rebuilt/executables.sha256 2>target/replay-run.err
python3 -B verify.py target/restored
```

`rebuild.sh` archives only the two trusted product commits, checks lockfile
SHA-256s, builds `--release --locked --offline`, records tool versions and
reports each executable hash against the original. Both tested rebuilds
matched the original SHA-256s in `PROTOCOL.md` exactly. For identical binaries
you may omit the last digest-file argument to `compare.py` to enforce the
original pins directly. If bytes differ, record that discrepancy; supplying
the rebuild receipt checks the actual pair against that receipt, **not**
the original hashes. The run writes the hashes it used in the replay directory.

The tested post-retirement replay fetched all 24 pinned heads into inert bare
repositories, verified all 120 parent, subject, gold and snapshot commitments,
and reproduced every opaque trial and every non-timing aggregate field.
`verify.py target/restored` checks these observations and aggregates against
the originals, excluding timing and RSS from cross-run equality. This was a
reproduction check, not another blind sample or a replacement for the results.
