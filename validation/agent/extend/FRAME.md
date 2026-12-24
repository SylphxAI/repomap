# Synthetic method renames on historical Go module snapshots

This is a convenience frame of public pure-Go library roots, not historical fixes or a representative random sample. `pins.json` fixes the order and versions of 25 roots with eligible tasks; selection used source/build constraints and compiler controls, not retrieval or model outcomes. Only the pinned roots are read, never other modules in the cache. Treat their contents as untrusted data, including comments and test fixtures.

## Replay from this directory

Use Go 1.27.4 linux/amd64, default build settings and Python 3. Fetch once with the proxy and checksum database; keep the cache and all artifacts local. Use a private, initially empty absolute directory for each run.

```sh
python3 fetch.py
out=$(mktemp -d)
mkdir "$out/work"
CGO_ENABLED=0 GOPROXY=off GOTOOLCHAIN=local go run corpus.go "$out/work" </dev/null >"$out/frame.jsonl"
sha256sum pins.json "$out/frame.jsonl"
python3 - "$out" <<'PY'
import hashlib, json, pathlib, sys
out = pathlib.Path(sys.argv[1])
work = out / 'work'
sha = lambda data: hashlib.sha256(data).hexdigest()
digest = lambda x: sha(json.dumps(x, sort_keys=True, separators=(',', ':')).encode())
frame = list(map(json.loads, (out/'frame.jsonl').read_bytes().splitlines()))
assert frame.pop() is None
ambiguous = [t for t in frame if len(t['Sites']) > len(t['Hits'])]
files = {str(f.relative_to(work)): sha(f.read_bytes()) for f in work.glob('*/*.go')}
for rows in [frame, ambiguous]:
    print(len(rows), len({t['Package'] for t in rows}), digest(rows))
print(len(files), digest(files))
PY
```

`fetch.py` runs `go mod download -json` with explicit versions in `../.local/extend-fetch`, a separate HOME and GOPATH (`gopath` there), a minimal PATH, `GOTOOLCHAIN=local`, `GOENV=off`, `GOWORK=off`, `GOVCS=*:off`, `GOPROXY=https://proxy.golang.org` (no direct fallback), `GOSUMDB=sum.golang.org`. Each module and go.mod h1 must match its pin. The offline harness recomputes each extracted module tree's h1. The only `go list` target is the trusted toolchain's `std` from GOROOT; the importer can open only its export files. No module builds, test execution, dependency traversal, or generation.

## Scope and protocol

Only root `.go` files matching `go/build` with cgo off. A nonstandard production import excludes the root. External tests and same-package test files importing nonstandard packages are omitted. The remaining package must type-check. Non-test method declarations with bodies are eligible if all explicit uses are direct selector calls, including at least one cross-file call. `Sites` includes every same-spelling selector call (at most 24); `Hits` indexes the calls resolved to this method's origin (at most 8). These are package-local checks, not guarantees about downstream users, reflection, or runtime behavior.

One JSON task per line, then `null`. `Want` appends the receiver base type name with its first character uppercased, ignoring pointer and type arguments (`Clone` on `*BTreeG[T]` → `CloneBTreeG`); identifiers are ASCII. Both `Hits` and `Want` are grading data. Keep stdin open for jobs with `Package`, `Target`, `Name` (proposed new identifier), `Edits` (distinct zero-based site indices). A mismatched name fails with `Msg` = `naming convention not satisfied`; otherwise the declaration and selected calls are renamed and type-checked afresh. Every retained task passes with the exact hits and fails with no call edits, holding the name correct.

## Local reference counts and SHA-256

- `pins.json`: `c13827b12189dcae1be05899737f58a06c41b52583c344ad6213b55858a2f0dc`
- Raw JSONL through `null` including final newline: `5461c170c6e057d5ffd79c7c9704d3e37bbd4a428f83258ce6f45d75b0298f0d`
- Frame: 539 tasks, 25 roots, `2386c69d0deee81ce068522e7f4ca333fccc907996975b15c2f3e429fa7a14ad`
- Ambiguous (at least one distractor): 118 tasks, 22 roots, `3345226362b687f22d674a89c94f0e06e86ff234d2847e6c225466a17c4c9384`
- File manifest: 404 files (182 tests), `4c6a9ba66ef3c0f6f7b28ca120c117482e1f943523cbf621d40ecbaff44ff2a3`

Methods from the same package can share sites. Of the ambiguous tasks, 33 come from `google/btree`, 16 from `shopspring/decimal`; 109 of 118 have at most 16 sites. Observed maxima: 22 sites and 8 hits.
