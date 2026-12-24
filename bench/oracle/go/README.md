# Go standard-library truth generator

From the repository root, use a native Go toolchain (tested on Go 1.27.4, linux/amd64). No Go module, third-party packages, or indexer are needed.

```sh
go run bench/oracle/go/main.go
# Or choose a subset and fresh output locations:
go run bench/oracle/go/main.go -roots /tmp/sample-src -out /tmp/sample-truth strings encoding/csv container/heap
```

Each stdout line lists **one package root**, its JSON path, file count and query count, tab-separated. Pair `/tmp/go-packages/<import-path>` with `/tmp/go-truth/<import-path-with-slashes-replaced-by-underscores>.json`. For instance, `encoding/csv` uses `/tmp/go-packages/encoding/csv` and `/tmp/go-truth/encoding_csv.json`. Do not scan the common parent as one repo. Use fresh directories when changing the toolchain, build settings or package selection; the generator does not delete old results. Nested packages such as `regexp` and `regexp/syntax` need separate staging trees.

`go list -json` selects active `GoFiles` and same-package `TestGoFiles` from the installed standard library. The generator copies those exact sources, parses them and checks them together with `go/types` and the gc export-data importer. Build-excluded files, external test packages (`XTestGoFiles`), assembly, test data and imported dependencies aren't staged. Packages requiring cgo are rejected. This is a source benchmark, not a runnable copy of the test suite. Record `go version` and build settings when reproducing a run.

Each JSON document has `repo` (import path), `revision` (toolchain version), and sorted `queries`. IDs use the package-relative file, physical declaration start line (one-based), and simple name, e.g. `heap.go:100#down`.

- **Callers and tests:** every package-level function and method declaration, including internal test helpers, `init` and declarations with no callers, gets a query. Direct call expressions resolve by object identity, using the original declaration for instantiated functions and methods. Function literals inherit the nearest named declaration; package initializers use `file.go:1#<module>`. No runtime targets are guessed for function variables or interface dispatch. `tests` is the set of `_test.go` files containing the target or any reverse-reachable caller, including through recursive cycles.
- **Implementors:** every defined package-level interface gets a query. A local defined non-interface type `T` appears once if `types.Implements` succeeds for either `T` or `*T`, including promoted methods. Aliases do not introduce new types. Empty interfaces are included.

All answer lists are sorted, duplicate-free arrays, including `[]` for empty results. As a spot check on Go 1.27.4, `heap.go:31#Interface` includes the pointer-only `heap_test.go:12#myHeap`, and `heap.go:100#down` reaches `heap_test.go` transitively.
