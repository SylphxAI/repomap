# Independent Python binding trial • T-4704 for T-4699

Read `REPORT.md` for the decision, results and limitations. This is a measurement archive only. No product files or need to run or import the studied software.

## Trace

`commitment.json` transcribes the independent, hash-only PG record (DOC-2801 rev 1, check against repomap SSOT `t4704-seal`). Match `sha256sum LOCK` against `cc777bff8ac4355b3afb7d381d8f81685bf6403d88d90bfc7e3d5e9f7eba41b4`. `LOCK` binds `SEAL` and protocol, runner and pins; `SEAL` binds preregistration, exact parent clauses, panels, labels and mining/validation code. Timestamps UTC. Before freeze only hashes were shared; the worker workspace was private to the evaluator. `PRE` and `PROTOCOL` are normative, not a post hoc description. Reduction code is not part of those commitments. No tuning/retrials; smoke/calibration only on unrelated toy prior to trial.

### Read or recompute (no contestants needed)

Use Python 3.11.2 stdlib, normal assertions enabled; no project packages, no project PYTHONPATH. Work in a copy of the archive named `hold/`. From its parent:

```sh
(cd hold && sha256sum -c --quiet LOCK SEAL RAW)
python3 hold/reconstruct.py
python3 hold/score.py
python3 hold/paired.py
```

`inputs`, `labels`, `origins`, `raw/<id>`, `scores` are JSON Lines. H historical / C counterfactual, B break / R repair, D dynamic. Join by id; strip final B/R to join origins. Input paths relative, each value is full source text. `labels.sites` = [after file, 1-based line, 1-based start column, exclusive end column, valid before, valid after, origin type]. All tests ASCII. `scores` expected/before/after/pred are site index sets (0-based strings, `!` off-site); before/after record binding alarms (RepoMap only after); pred subtracts pre-existing errors and for rivals also sites already alarmed. `under` indicates insufficient checked count; `explicit` includes skipped/incomplete/deferred. Times ns, rss KiB. Each raw record identifies tool/state, affinity and one or two CLI stages with original argv, `t` epoch ns, elapsed `ns`, CPU s, peak KiB, return code, timeout and complete captured stdout/stderr. These are isolated temporary paths. Summary accuracy fields in %, not fractions. Groups overlap and classify migrations, shared by B/R (e.g. mixed includes at least one valid unchanged shape under both signatures on B, typed/untyped are existential among real before sites). `paired.csv`: 10,000 paired project bootstrap draws, 2.5/97.5% nearest-rank endpoints, candidate alone and candidate minus opponent, exact/control/precision/recall in percentage points. Undefined draws counted, no interval when not fully defined. `best` reselects highest breaking exactness then lowest p99 among the six external rivals per draw. Includes incurred cost of failures. Ten equal-size projects per scored panel, so exact and control counts out of 100 also equal macro percentages. No family-wise adjustment or claim that a degenerate bootstrap interval proves a population parameter.

### Gold provenance

`origins.source` carries public GitHub owner/repository, `commits` [child, parent] or singleton [head], `path` definition, `file` caller, `blobs` definition blob IDs then lines (oldest first), `source` caller blob ID(s), name, old/new parameter vectors [name, `inspect.Parameter` kind number, default-present], and original sites [reference name, enclosing function name, typed flag, line, byte offset (0-based), [positional count, keyword names]]. In H, child site sequence corresponds by matching enclosing function/reference and lexical order. This measures **replay of real changes**: old caller invalid with child signature vs actual repaired shape, not necessarily a failure that shipped or evidence of developers' intent. C changes signatures on real public code shapes, not a claim about actual history. No dynamic code execution. `validate.py` read commit parents, trees and blobs in local bare `mine/<repo>` via Git and rederived the original shapes; stdout in `verified`. To independently repeat source checks obtain the referenced public commits into bare local Git repos (including parents; avoid a shallow boundary at H children), then from parent `python3 hold/validate.py | diff -u hold/verified -`. Registry of pinned selections is `origins`; not a moving Git HEAD. `clone`, `hist`, `cf`, `scan.py`, `extract.py`, `prepare.py` document mining and construction, not a requirement to re-mine. `reconstruct.py` checks projections byte-for-byte directly from provenance with pinned rendering code.

Purpose sample: look for diverse, direct sites (including imports, keyword calls, multiple callers), avoid wildcard imports, detect name collisions, omit decorated functions and ambiguous original bindings, require explicit args. AST syntax slices retain binding-relevant shape, not original values, default expressions, body code, directory structure, typing context, nested scopes, dependencies or file sizes. Module/alias names and caller names can be normalized; caller typed status represented with `-> None`, arguments inert, functions plain. Inside the trial the target is unambiguous by construction, either local or via `from api import …`; no need for dynamic assumptions about the full application. Includes generated neighboring callers, pre-existing errors and other-module decoys in addition to the real sites. Exclude simultaneous positional-only + **kwargs (inspect corner case); no splats except separate ambiguity challenge. `inspect.Signature.bind` with sentinels (not type compatibility, not analyzer agreement) determines site validity. Never import, install, build, run, or use configs/plugins from these repos.
### Independent replication (not a second attempt at this trial)

**Keep the archive immutable.** Use a fresh Linux sandbox with Python 3.11.2 stdlib, libseccomp2, Git, Node and the toolchain/CPU layout in `platform`. To replay the CLI workload in a new directory, start from the sealed files only. In this example `A` is the absolute archive root. The acquisition/build commands below are preparation of contestants only, not part of a timed review; prefer a prefilled package cache. Do not fetch studied projects for this. They play no part in running the trial or reducing its receipts.

```sh
set -eu
mkdir hold
cp "$A"/{LOCK,SEAL,PRE,PROTOCOL,contract.json,inputs,labels,origins,prepare.py,extract.py,scan.py,validate.py,verified,requirements.txt,package-lock.json,package.json,run.py,score.py,paired.py,reconstruct.py} hold/
(cd hold && sha256sum -c LOCK SEAL)
python3 hold/reconstruct.py
uv venv tools --python /usr/bin/python3
uv pip install --python tools/bin/python -r hold/requirements.txt
cp hold/package*.json tools/
npm --prefix tools ci --ignore-scripts
export CARGO_TARGET_DIR="$PWD/build"
for d in base ship; do
  case $d in
    base) revision=bf30095195bae336dd903906f4d25e7a92a44010; out=baseline;;
    ship) revision=e4b28697caf389c70062c60e466fd3fb3305ad6b; out=candidate;;
  esac
  git clone -q --no-checkout https://github.com/SylphxAI/repomap.git "$d"
  git -C "$d" checkout -q --detach "$revision"
  (cd "$d" && cargo build --locked -j10 --release --bin repomap)
  cp "$CARGO_TARGET_DIR/release/repomap" "$out"
done
# Now offline; CPU ids 2..15 available; asserts and seccomp enabled.
python3 -u hold/run.py contest
(cd hold && LC_ALL=C sha256sum raw/* >RAW)
python3 hold/score.py
python3 hold/paired.py
```

Compare accuracy, diagnostics and resource distributions, not transient paths, clocks, hashes of regenerated receipts or bootstrapped timing intervals byte-for-byte. `platform` contains actual binary and Cargo lock hashes. `tool-tree.sha256.gz` pins regular installed files in tools/{bin,lib,node_modules} excluding bytecode and __pycache__; including generated files (e.g. launchers can be path-dependent). Files in `build*.log` record both release builds. The actual build reused one target dir and explicitly refreshed the second core source mtime to guarantee recompilation (no content change); both checkouts clean. Python package freeze, npm lock and runner were committed to before freeze; the actual post-freeze installations used exact top-level pins in clean directories and matched those commitments. These checkers are *measurement competitors*, not dependencies of the product.

### Custody and additional checks

2026-12-24 UTC, independent evaluator wrk-t-4704-11717. Progress-ledger hashes in `commitment.json` (PG document 11:51:46) precede even PR creation (12:01:48). Pre-freeze reduction draft manifest `DRAFT` SHA-256 `562c56ae6242545141421b85b64cf85499473701e77138b317eec069b4f2710e` also progress-stamped while #228 open. `freeze.json` records the first merged feature PR to main (GitHub pull list filtered by head `SylphxAI:feat/python-binding-impact`; merged_at 12:18:21; the Git commit timestamp is earlier). Candidate's only parent is the exact baseline. No pre-freeze exposure of the holdout; no access to builder grading. Custody evidence is task isolation, private worker filesystem and server-timestamped content commitments, not hardware attestation.

The evaluator parked for the delivery signal; worker-local scratch did not persist across that park. **Before any panel runs**, the same custodian recovered the committed scripts from private task history, regenerated the panel from bare Git, revalidated every provenance record and required every sealed byte to match the pre-freeze hashes (including provenance, inputs and labels); `reconstruct.py` additionally regenerated from the pinned selection. No substitution or change of seed. `contest.log` records those gates and the single invocation (runner also checks `SEAL` itself). `goldcheck.py` is an additional post-freeze check on the original labels, using direct AST slot consumption on all projected sites rather than `inspect`, with output in `goldcheck.txt`. Neither provenance check nor reduction executes project code. No search/retrieval tests, prior discovery targets, or builder-selected benchmark materials.

### Receipt audit and reduction

`launch.sh` is a record of the original launch (not the replication entry point): at that time `hold` contained the reduction draft now under `draft/`, and mining intermediates were in the parent directory. `RAW` SHA-256 `de95018b667c4391e40fd4f2809407786b4eb93fe7c5043e0fff78f92819bd4e` covers every per-edit receipt, archived in `c532146cd08a6a2f8ccb87325e43af94a5a4ccf4` before scoring. The pre-freeze draft is retained for comparison, **not** a second score. Only `score.py` differs from its draft: skip 628 blank mypy JSON output lines and, under the locked unclassified-code audit, recognize four mypy `misc` messages saying `gets multiple values for keyword argument` as binding errors, credited like `call-arg` (also separately counted in `rules.txt`, not four additional alarms). No contestant reruns. `tail.py` is post hoc, independently recomputes the warm best-rival interval by fully expanding draws and counts signs, no score or decision rule changes.

For an integrity check including all saved reductions, use a clean copy of the archive and run from its root (GNU coreutils, bash). The three `draft/` files alongside `DRAFT` are historical only. `MANIFEST.sha256` covers all tracked files except itself.

```sh
set -eu
sha256sum --quiet -c MANIFEST.sha256 LOCK SEAL RAW
(cd draft && sha256sum --quiet -c DRAFT)
python3 -B reconstruct.py
python3 -B goldcheck.py >goldcheck.txt
python3 -B audit.py >audit.txt
python3 -B score.py >rules.txt
python3 -B paired.py
python3 -B consistency.py >consistency.txt
python3 -B tail.py >tail.txt
sha256sum --quiet -c MANIFEST.sha256
```

`audit.py` checks the schedule and receipts, explicit input file lists or full product argv, and reconciles candidate locations in `verification.python_calls` plus `diagnostics` to every static target site. `audit.txt` first examples are in schedule order; `rules.txt` uses input order. `consistency.py` compares cold and warm reductions except resource fields and rechecks edit counts, paired outcomes, sets and clearance. Exit 1 with diagnostics isn't a crash. Captured stderr was the product finding notice or a Pyrefly info count. The D rows in generic site-count fields compare to an empty placeholder; use D for non-clearance only, not site accuracy.
