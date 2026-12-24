# Prospective panel: real TypeScript declaration compatibility

Natural maintenance edits over the 3,718 first-parent edges of DefinitelyTyped/DefinitelyTyped from e67fdb2c46703af9cd737e7c461c768d654c22d7 (exclusive) to 21f1da147ae863aae0cf6b687cdacd77182d0ac5. One package per change, one existing declaration file changed, one `.ts` test changed or added, limited size, other project files ignored. Fixed TypeScript 5.9.3 compiler host, no scripts or writes, no external dependencies resolved. For each edit require pre-change declarations and old test compile, at least one error in the example test and no non-test errors or unused `@ts-expect-error` diagnostics with old declarations, both tests compile independently on new declarations. No claim about full integration or other tests. No running the examples. No public raw code or prompts. Commits from 2025 onward, not a guarantee of no training contamination. Not SWE-bench or D+.

Input preflight before retrieval or inference: 469 small changes, 426 in-scope snapshots, 92 with compiler controls. An earlier directive filter excluded even unchanged suppressions in tests and had 63 passes; final version allows unchanged directives only. **All 48** controlled one-line inserts or replacements (one added line, zero or one removed), 35 packages in one repository. Panel SHA-256 over LF-joined commit IDs, no trailing LF: `c5c36290a313d80f66aa0c474402821e4820bc571ca9300a5e37e183125447c4`. Keep all failures. The model will see an excerpt and a compiler error from the new positive example as a request, not the declaration edit or old vs new tests. Require compiler success and a match to normalized maintainer syntax, allowing only narrowly defined reorderings of an inserted member. See `judge.cjs`. This stringent outcome can undercount alternative valid implementations.

Data only, private scratch D (absolute). Use Node v22.24.0, `npm ci --ignore-scripts --no-audit --no-fund`, run the two `test-*.cjs` programs under Node. No package checkouts. Provision compiler and upstream objects only; all subsequent work local.

```
umask 077
git init --bare "$D/dt.git"
git --git-dir="$D/dt.git" fetch --no-tags --shallow-since=2025-01-01T00:00:00Z https://github.com/DefinitelyTyped/DefinitelyTyped.git 21f1da147ae863aae0cf6b687cdacd77182d0ac5
python3 -B scan.py "$D/dt.git" > "$D/cases"
for i in 0 1 2 3 4 5 6 7; do node controls.cjs 8 "$i" < "$D/cases" > "$D/strict.$i" || exit 1; done
```
