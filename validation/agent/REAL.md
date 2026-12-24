# Preregistration: local historical repairs, T3840

Freeze before any model calls. No SWE tasks, holdout data, tuning, outcome selection, prompt iteration, or retries. Use **all eight** hand-selected CPython 3.12.0 → 3.12.12 maintenance changes: timed log rollover, HTTP response read size, Tk default bitmap, socket sendfile count, ZIP comment seek, TZ offset hours, HTML dangling opener, single-prefix argument abbreviation. Selected from release diffs for pre-existing one-line expressions with in-scope operands and small independently testable semantics, not from search/model performance. Human-written symptom reports, not upstream issue prose. One unmodified pre-fix corpus of Lib Python modules at depth one or two excluding test paths. No later code, tests, diff, target metadata or history in index. Public source means training overlap is possible.

## Locked design

* Python 3.11, offline CPU llama.cpp and exact GGUF in serve.sh. Temperature zero, seed 3840 + zero-based task number; one shared model search query (40 output tokens) then one model line repair (96 output tokens) per arm; cycle starting arm per task. No embeddings. No model-selected commands; query sanitized to words. Model sees symptom, shared turn and numbered source, not engine, scores, target or tests.
* Old `f1ae924` vs current `b8ae13d`: search 12 hits, first four unique symbol spans. Budgeted: same current binary, native `context --query ... --tokens 800 --limit 4`, only returned bodies, no refetch of omitted bodies. Common presentation ceiling 6500 UTF-8 bytes (ranked numbered lines, stop on overflow). This tests an actual product budget workflow, not an isolated budget scalar. Compare old/current directly, count identical prompts. No expectation they necessarily differ.
* Primary: number of repairs out of eight, paired wins/losses/ties current vs old and budgeted vs current. Require visible correct path and line, one replacement statement with original shell, correct behavior on independently specified boundary and regression inputs. Negative/positive controls: actual before must fail and actual after must pass for every task. Data-only restricted expression interpretation, never execute either source tree or model output. Not a full-suite result or proof of patch correctness.
* Secondary: visible faulty lines, failure reasons, charged prompt/completion/total tokens (shared query charged per arm; separately report physical usage); no cost claim on missing usage or failed calls, or an efficiency win inferred from fewer repairs. Keep empty, malformed and failed attempts. Retain requests, responses, tool outputs, timing and verdicts locally. Incomplete runs are incomplete, never substitute new trials. Small purposive related sample, one model, descriptive only. No PR or product changes.

## Reproduction

Design frozen at `67fa485`. The executable protocol is `historical.py` and `history_cases.py`; do not change them between arms. Run from `validation/agent`. On a trusted machine, stage the official CPython release archives (data only; never extract to the Python path), then run the non-model checks:

```sh
mkdir -p .local
for v in 3.12.0 3.12.12; do
  curl -q -fsS --proto '=https' "https://www.python.org/ftp/python/$v/Python-$v.tar.xz" -o ".local/$v.xz" || exit 1
done
python3 -m unittest -v test_historical
```

The checks verify SHA-256, 554 source files, exact before/after coordinates and 174 state rows across eight tasks, plus rejected output and presentation boundaries. Guards are compared by branch truth, assignments by type and value. The corpus is regular `Lib/` members matching one or two lower-case ASCII identifier components (digits allowed) with `.py` extension and no `test` substring. Standard-library code remains PSF-licensed; keep raw source and transcripts local. Natural similar code may exist elsewhere in the old tree. Reports name public APIs where relevant. These are isolated decision repairs: other changes in a maintenance release, broader input types, side effects, and integration are outside this judge. Empty retrieval still gets a repair attempt; empty query or call failure is a failure, never a free win. Query uses first 200 characters of space-joined ASCII words. Prompt and branch order are fixed in the script.

For **later model execution only**, stage release builds of the trusted RepoMap refs (full IDs in `historical.REFS`); keep build logs for provenance. Example with those commits fetched and dependencies cached:

```sh
set -eu
stage=$(mktemp -d)
for arm in old current; do
  ref=$(python3 -c 'from historical import REFS; import sys; print(REFS[sys.argv[1]])' "$arm")
  git worktree add --detach "$stage/$arm" "$ref"
  (cd "$stage/$arm" && cargo build --offline --locked --release --bin repomap --target-dir "$stage/build")
  cp "$stage/build/release/repomap" ".local/$arm"
  git worktree remove "$stage/$arm"
done
```

Use the unchanged `bash serve.sh` in a dedicated terminal (prefetch its two pinned files for a fully disconnected run). Use an isolated nonprivileged local environment with only loopback networking, an idle server and a private temp directory. The harness verifies the local GGUF digest and server alias, not remote process identity; operator must use this exact launcher. Only fixed CLI executables run with a minimal environment, separate private temp roots, no shell or model-supplied paths. No execution of CPython archive code, test code from archives or generated statements. Then:

```sh
python3 -u historical.py run
python3 historical.py summary
```

One fresh `.local/historical/` only, no overwrite/resume. Preserve the manifest and append-only `raw.jsonl` even on interruption; summary refuses partial sets. Maximum 8 query and 24 fix calls. The byte ceiling is not a tokenizer limit; report overflows as failures. No timing claims. Unlike the two synthetic trials this measures selection and line repair in a real, much larger historical tree, including omission by the native budget, but retains a deliberately constrained output language and a small-model formatting burden.
