# History training inputs only

`training.samples(cache)` streams `(repo, base_sha, files, cases)` in `PINS`
order, one snapshot at a time. `files` maps relative paths to raw bytes;
`cases` pairs Git subjects with `{path: [(first, last), ...]}`. Do not execute,
print, publish or commit the external data. The cache path is private scratch
space, **not** a trusted Git repository: each pin gets a fresh temporary bare
repository removed on completion. No checkout, hooks, external diff, textconv,
credential helpers, submodule fetches, or ambient Git configuration. Fetch
requires direct public HTTPS access to GitHub. Errors abort the run.

## Population and assumptions

* Fixed release commit IDs of established pre-2020 public projects spanning
  C, C++, C#, Go, Java, JS, Kotlin, PHP, Ruby, Rust and TypeScript. Independent
  allowlist, disjoint from open DEV repositories. No benchmark inputs or
  sealed cases are read. Subject exclusions for security topics are heuristic.
* Fetch depth 800; read exactly 750 first-parent records ending at the pin.
  Use adjacent pairs, oldest first; the child must be non-merge, and both
  committer timestamps must fall in 2022–2025 UTC. A nonempty Git `%s` is
  used verbatim, including any paths or filenames. No deduplication.
* Source universe: all regular blobs matching the pin's suffixes, including
  tests. Gold is **all** content-changing `M` paths in scope (no rename
  detection; no additions, deletions, type or permission-only changes).
  Keep both single- and multi-file examples without truncation. Git `-U0`
  old-side hunk intervals are 1-based inclusive; pure inserts give `[]`.
* Per repository, segment eligible commits into consecutive windows of 16.
  The first parent of the earliest candidate is the base. First-parent
  traversal guarantees ancestry; if **any** target is absent or has a
  different blob ID from its parent version, discard the whole example.
  This favors less frequently touched files; non-target context can be stale.
  Fail above 10,000 files or 50,000,000 bytes per emitted snapshot.

## Replay (Linux, Python 3.11.2, Git 2.39.5)

From `validation/train` (standard library only). Git version matters for
hunk boundaries. The aggregate digest covers ordered identities, subjects
and gold; the pinned base trees determine file contents.

```sh
python3 -B -m unittest -v
python3 -B - <<'PY'
import hashlib, json, pathlib, tempfile
from training import samples
h = hashlib.sha256()
n = multi = snapshots = max_files = max_bytes = 0
with tempfile.TemporaryDirectory() as scratch:
    for repo, base, files, cases in samples(pathlib.Path(scratch)):
        snapshots += 1
        max_files = max(max_files, len(files))
        max_bytes = max(max_bytes, sum(map(len, files.values())))
        assert 1 <= len(cases) <= 16
        for subject, gold in cases:
            assert subject and gold and gold.keys() <= files.keys()
            n += 1
            multi += len(gold) > 1
        h.update(json.dumps([repo, base, cases], sort_keys=True).encode())
print(snapshots, n, multi, max_files, max_bytes, h.hexdigest())
PY
```

Observed from all 13 pins: **197 snapshots, 1,441 examples** (590 single,
851 multi), maxima 3,293 files and 28,852,830 bytes. Digest:
`54b873079f596a739583e5530f9c1a8b6bfb37cb8037262010763f3675b2fe23`.
