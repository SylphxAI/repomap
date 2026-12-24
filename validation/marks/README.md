# D+ fixed-context mark localization

The [preregistered](PROTOCOL.md) exact-any gate **passed** against both
comparators on a single-use panel: 480 changes in 96 previously unseen projects,
16 primary languages, 288 multi-file, 54 insertion-only (scored as misses).
Zero errors. This is a local **research client**, not a change to RepoMap.
It marks **one** interval in each of the top ten contexts. Exactness requires
path and both old endpoints; no credit for union with the context. The same
original context remains available for reading. A mark alone frequently
misses the edit: don't substitute it for the context.

|At ten|Native|Lexical|MOSAIC|M vs native W/T/L; paired 95% CI (pp)|M vs lexical W/T/L; paired 95% CI (pp)|
|---|---:|---:|---:|---|---|
|Exact any|15|35|56|41/439/0; +6.04 to +11.04|27/447/6; +2.29 to +6.67|
|Exact any, multi|11|24|39|28/260/0; +6.60 to +13.19|18/267/3; +2.43 to +8.33|
|Exact all old|1|4|7|6/474/0; +0.21 to +2.50|3/477/0; 0 to +1.25|
|Exact all old, multi|0|0|0|0/288/0; 0 to 0|0/288/0; 0 to 0|
|Overlap any|229|84|100|0/351/129; −31.04 to −22.92|31/434/15; +0.83 to +6.04|
|Overlap all old|67|6|9|0/422/58; −15.00 to −9.17|3/477/0; 0 to +1.25|

**Multi-file exact-any rose from 3.82% to 13.54%, not a single complete
multi-file exact hit.** Of 5,121 old spans, exactly 15 / 36 / 61 matched;
for 2,649 multiline labels, just 1 / 0 / 3. Inclusive lines in marks: 4,800
lexical, 5,188 learned. Full contexts: **525,910** lines regardless of arm.
Shared All@10 (distinct paths) 307/480, multi 135/288; complete within ten
raw slots 295/480. No file or token gain. Added client time including reads
for both projections median 85.82 ms, p95 344.84 ms vs warm search median
1.31 ms. Not editor latency. [Complete results and timing](aggregate.json).

Gate required positive lower bounds on exact-any vs both, positive multi-file
exact-any net vs both, no failures or containment violations. Other outcomes
exploratory. Resampling paired repositories doesn't address selection bias.
Small recent projects; subject queries, not issue reports. No inference to
other benchmarks or agent success. Protocol `97a4c62`, seal `d1d399b` pushed
before any searches, [retired](RETIRED.md) `69789db` before publishing pins.

## Reproduction

Run `python3 -B analyze.py` in `validation/marks` for offline verification
of digests, all trial containment, aggregates and paired intervals (Python
3.11 standard library). No intended use of pins or observations for development.
For a full independent replay only, never repeat discovery. Requires HTTPS
access to the historical public pins; missing pins, redirects or digest changes
are fatal. Bare Git only. Keep the replay workspace and logs private. Do not
execute third-party project code. Timing/RSS and rebuilt binary digests may
vary. Original environment x86-64 Linux, rustc 1.100.1, Git 2.39.5, Python
3.11.2. Prepopulate Cargo dependencies and the Potion cache (see `SEAL.json`)
first. From this branch in a clean trusted clone with `bf30095` available:

```sh
set -eu
umask 077
export XDG_CACHE_HOME=${XDG_CACHE_HOME:-$HOME/.cache}
export PYTHONHASHSEED=0 OPENBLAS_NUM_THREADS=1
stage=$(mktemp -d)
python3 -m venv "$stage/venv"
. "$stage/venv/bin/activate"
python -m pip install --only-binary=:all: -r ../train/requirements.txt safetensors==0.6.2 packaging==25.0 networkx jinja2 sympy==1.14.0 typing-extensions filelock fsspec
python -m pip install --only-binary=:all: --no-deps --index-url https://download.pytorch.org/whl/cpu torch==2.8.0+cpu
python -m pip check
mkdir "$stage/merged"
git -C ../.. archive bf30095195bae336dd903906f4d25e7a92a44010 | tar -xf - -C "$stage/merged"
(cd "$stage/merged" && echo '19c9bf22192313829e317a6e8259fbe90bdaa9364884d3dd78c38f8cfaa37463  Cargo.lock' | sha256sum --check && cargo build --release --locked --offline --target-dir "$stage/build")
binary=$stage/build/release/repomap
sha256sum "$binary" | cut -d' ' -f1 | tee "$stage/rebuilt.sha256"
python -B custody.py restore "$stage/pins"
python -B measure.py "$stage/pins" "$binary" "$XDG_CACHE_HOME" "$stage/rebuilt.sha256"
python -B analyze.py "$stage/pins"
```
