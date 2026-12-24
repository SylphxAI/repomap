# Offline keyword feature capture

This standalone Cargo package takes one **inert, unchanged source tree** as
its sole argument. From the repository root:

```sh
export CARGO_TARGET_DIR=/tmp/t3840-features-target
cargo build --release --locked -j4 --manifest-path validation/train/Cargo.toml
printf '%s\n' '{"query":"adjust signal level"}' | \
  "$CARGO_TARGET_DIR/release/repomap-features" /tmp/synthetic-tree
```

Stream multiple requests to reuse the in-memory keyword index. Index caching
and embeddings are disabled. The collector does not request history or read
training labels. Each input record gets one flushed JSON object on stdout;
invalid records and records larger than 1 MiB (including newline) return
`{"files":[]}`. There is no cross-query feature state.

- `files` preserves first occurrence in the default search with `limit: 100`.
  `x.rank` counts distinct files from 1, `x.hit_rank` counts original hit slots
  from 1. Score ratios use the leading or adjacent file. Graph features use the
  first five distinct paths, excluding self. Content coverage uses hit snippets;
  symbol coverage uses hit symbols and up to 512 indexed names per file.
- Both `x` maps have numeric values and fixed keys within their row type.
  Coverage is a fraction of weighted query terms (at most 32), emphasizing
  the first line, identifier forms and terms rare among current contenders.
- Only the first ten files get `lines`. `start` and `end` are **1-based,
  inclusive**. Up to 26 nonblank single lines and 10 multiline proposals
  (at most 10 lines each) come from hit and snippet neighborhoods, a sample
  of up to 1,536 source lines, short hit spans and delimiter continuations.
  Source features inspect prefixes of up to 512 bytes per line. Site priors
  refer to the current search hits, not change history. These are inspection
  candidates, not parser-verified statement boundaries. A file with no usable
  source or a failed source digest check gets an empty list.
