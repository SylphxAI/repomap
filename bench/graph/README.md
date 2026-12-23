# Direct caller regression suite

Run from the repository root with Python 3.9+ and a built RepoMap CLI.

```sh
python3 -B -m unittest discover -s bench/graph
python3 bench/graph/callers.py target/release/repomap > callers.json
```

The script writes authored Python, TypeScript and Go fixtures to separate
temporary roots. It queries each leaf by `context path:line --json`, with a
temporary cache and embeddings off. It never builds or runs fixture code.
The report includes hashes of both the runner (including fixtures and
labels) and the binary. Compare builds with the same runner hash.

Each language tests 12 client functions against nine leaf functions. The
`TRUTH` manifest fixes 11 positive and 97 negative directed pairs per language.
The three fixtures share a template. Pooling the 33 positives and 291
negatives gives a micro score, with **no** credit in F1 for true negatives.
Precision is TP / (TP + FP), recall is TP / (TP + FN), and F1 is
2TP / (2TP + FP + FN). Empty predictions yield null precision and zero F1.
A wrong module can cost both a false positive and a false negative. Each
error is listed with caller and callee.

- Two modules exposing `Decode` are imported together. A third is absent.
- `Renamed` calls `red.Store` via a renamed import in Python and TypeScript,
  and an unambiguous local function binding in Go. A separate module exports
  `Convert`, the same name as the alias.
- `Shadow` calls a callback supplied by the caller. That contributes no
  statically bound edge to any leaf. Taking a function as a value and
  making an indirect call through another client function also contribute
  no direct edge to a leaf.
- Repeated calls to the same leaf from one function count once. Client to
  client calls fall outside the scoring universe.

Missing targets, malformed responses, wrong source identities, deferred
files, possible response truncation and command failures invalidate the
run. An empty list of callers is a valid prediction. Exit status validates
the measurement only. Compare per-language error sets as well as pooled F1
to check regressions.

These deliberately adversarial examples are a first-party regression test.
They do not estimate accuracy on unseen projects, measure runtime dispatch
or support comparisons against scores on another corpus.
