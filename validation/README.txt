Independent C1 synthetic, nonblind live probes. All runs in new scratch repositories.
Binary observed via sha256sum before/after, pinned inside receipt.py. Git 2.39.5;
Python 3.11.2 stdlib for writing data, subprocess capture and receipt comparisons
only. No fixture was executed, typechecked or imported. No production source needed.

Reproduce in a new empty directory (not in the original evidence directory):
  cp /tmp/c1independent/{*.py,binary.sha256} .
  sha256sum -c binary.sha256
  for n in $(seq 1 16); do /usr/bin/python3 -B stage$n.py || break; done
  /usr/bin/python3 -B summarize.py
Each stage ran separately, some concurrently; ordering between disjoint scratch
repos is immaterial. receipt.py supplies exact isolated env, git commands, fixed
synthetic commit date and required Git identity. For each phase it writes the full
working tree afresh on the same initial git HEAD, records the diff, and runs:
  /tmp/repomap-4699-main impact --changed
  /tmp/repomap-4699-main impact --changed --json
REPOMAP_EMBED=0; cwd is the scratch repo. No preindex, oracle, tests-only or other
filters. Verifies diff unchanged after each call. Every JSON line of receipts.jsonl
has exact cwd/argv, phase, exit, stdout/stderr byte lengths. The working directories
in repos/ are left on the final phase and excluded from the compact archive.

Evidence in raw/<fixture>/:
  HEAD (git log); base.patch (all base files), <phase>.patch (relative to base;
  not cumulative), <phase>.txt, <phase>.json (unmodified stdout), .err suffix for
  nonempty stderr only; receipts.jsonl. receipts.tsv is derived, not raw. Column
  locators in TSV use line:column (dash where absent). summarize.py checks the
  parity of both formats, stderr/exit, and case-specific matrix expectations.

Matrix (18 repos, 40 text+JSON pairs): stages 2,4,7,8,16. Python free-function
binding only. Same file and imported; annotated and unannotated. Stages:
  2 py-{typed,plain}-*: new required positional bay. Caller also edited to make
    middle site valid, first and last broken in distinct ways.
  4 kw-*: remove keyword-only grain default; 4 calls in a single return line,
    two still valid. No caller edits in broken phase.
  7 rename-*: rename optional keyword unit to currency; local or from-import as
    alias; four calls include a multiline one. Caller unchanged in broken phase.
  8 posonly-*: positional-only rows; module alias and local, typed.
 16 triad-*: remove default from keyword-only insured; one valid, one broken,
    one unresolved **options in one caller. Then repair only the certain break,
    then replace unpacking with explicit keyword. Caller unchanged in broken phase.
All 18 certain-break phases high exit 1 both formats (30 breaks, 28 valid sites,
4 explicit incomplete sites). All four unresolved-only phases unknown exit 0,
not clean. All 18 final controls low exit 0, 62 valid, zero skipped/diagnostics.

Other probes (109 text+JSON pairs; NOT a pass tally): stages 1/3 TS and JS scope
checks, 5 Python annotation-only changes, 6 unpacking, 9 resolution, 10 method
boundary, 11 duplicate/excess/variadics, 12 layouts, 13 imports and expressions,
14 signature corners and preexisting, 15 name shadowing/indirect references.
Not every 'broken' or 'repaired' phase label implies a determinate finding.
Known limits: unsupported unpacking (even literal), ambiguity, and indirect
references may remain UNKNOWN despite a repair; the incomplete location can be
a reference or definition, not the invocation. Method probes (instance, class,
static) returned low/skipped=1 without explicit incomplete despite a newly invalid
positional call. Python annotation-only changes were not type checked (0/0).
JS skipped; TS arity detected but not union narrowing. UTF-8 byte column observed
(edge-unicode, second rack starts at byte 31, character 27). No general claims
about type safety, method support, dynamic dispatch, or untested repositories.

Pod-only diagnostic replay also included (not the published CI hardware): 192/192 correct, 129/192 <50ms; run scripts/validate.py on the two decompressed pod-*.json files. See workflow for published runner replay. No production code changes.
