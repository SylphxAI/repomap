# D+ read plans: first prospective evidence for a specific caller gain

**The preregistered primary test passed.** Reallocating line reads after
search gave six additional changes with at least one exactly localized old
interval, spread across five projects. No previous exact hits were lost.
Absolute accuracy is still low. This is neither a file recall improvement nor
proof of better complete multi-file localization or repair. The planner is a
research client, **not shipped** in RepoMap. Both arms share the same search.

|Outcome|Native|Client|W/T/L|Paired 95% CI (pp)|
|---|---:|---:|---:|---:|
|Exact any (primary)|7/240|13/240|6/234/0|+0.83 to +4.58|
|Exact any on multi|2/144|4/144|2/142/0|0 to +3.47|
|Exact all old|1/240|3/240|2/238/0|0 to +2.50|
|Exact all old on multi|0/144|1/144|1/143/0|0 to +2.08|
|Overlap any|124/240|129/240|14/217/9|−0.83 to +5.00|
|Overlap all old|40/240|42/240|5/232/3|−1.25 to +2.92|
|All paths in ten distinct files|150/240|150/240|0/240/0|0 to 0|
|Same on multi|63/144|63/144|0/144/0|0 to 0|

48 unique projects and owners, 16 primary languages, 20 insertion-only cases
(counted as range misses), zero errors. All ordered file slots unchanged. In
the first ten raw slots inclusive line count fell 169,459 → 159,962 (−5.6%);
no overspend on any request. This is not a token count. The client also has
a substantial cost: median added 59.56 ms, p95 128.17 ms for the held Python
planner including file reads, versus median 1.90 ms warm search. Not an
edit-update or startup measurement. Code and inputs frozen before collection;
seal `7216df4` pushed before any search, retirement `41d6f5e` before disclosure.
The Git subject proxy, small recent repositories and only six discordant pairs
limit inference. See [protocol](PROTOCOL.md) and [full results](aggregate.json).

## Verification and optional full replay

Run in `validation/reads` from this branch in a clean trusted Linux clone. The
archived aggregate can be verified **offline** with Python 3.11 standard library:

```sh
python3 -B verify.py
python3 -B score.py results.jsonl
```

This checks both published and sealed hashes and recomputes paired intervals.
File IDs are local to each case. See `PROTOCOL.md` for definitions, `RETIRED.md`
for the custody timeline. Discovery is historical and not replayable. **Do not
rerun collection**. The procedure below is for optional verification of the
retired results only; requires HTTPS access to GitHub for public pins, no
checkout or execution of third-party repositories. Use a disposable private
workspace and keep inputs and logs private. Missing pins, redirects or digest
mismatches are fatal.

Test environment: x86-64 Linux, rustc & Cargo 1.100.1, Git 2.39.5, Python
3.11.2 with `../train/requirements.txt`. Make sure the merge commit, Cargo
packages and model assets are locally available. `repomap model` can populate
`$XDG_CACHE_HOME` before comparison. The model and vocabulary must match
`SEAL.json`. Use the checksums in `PROTOCOL.md` to distinguish a rebuilt
executable from the measured bytes. Use fresh output directories:

```sh
set -eu
umask 077
export XDG_CACHE_HOME=${XDG_CACHE_HOME:-$HOME/.cache}
export PYTHONHASHSEED=0 OPENBLAS_NUM_THREADS=1
stage=$(mktemp -d)
python3 -m venv "$stage/venv"
. "$stage/venv/bin/activate"
python -m pip install --only-binary=:all: -r ../train/requirements.txt
mkdir "$stage/merged"
git -C ../.. archive bf30095195bae336dd903906f4d25e7a92a44010 | tar -xf - -C "$stage/merged"
(cd "$stage/merged" && echo '19c9bf22192313829e317a6e8259fbe90bdaa9364884d3dd78c38f8cfaa37463  Cargo.lock' | sha256sum --check && cargo build --release --locked --offline --target-dir "$stage/build")
binary=$stage/build/release/repomap
sha256sum "$binary" | cut -d' ' -f1 | tee "$stage/rebuilt.sha256"
python -B replay.py "$stage/pins"
python -B compare.py "$stage/pins" "$binary" "$XDG_CACHE_HOME" "$stage/rebuilt.sha256"
python -B verify.py "$stage/pins"
```

The last step compares all recorded path/range trials and scores, not timing
or RSS. Rebuilt bytes may vary with toolchain, build path or host. The bootstrap
conditions on the sampled projects and does not address sampling bias.
