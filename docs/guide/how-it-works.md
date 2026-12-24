# How it works

RepoMap 2.0 can [share an immutable index](/guide/snapshots) while each process overlays local changes. Symbol pages load on demand. Compatible changes reuse unchanged graph rows. Membership or namespace changes can still require a full link.

1. **Walk.** The [`ignore`](https://docs.rs/ignore) crate walks the repo in parallel, the same engine ripgrep uses. It respects `.gitignore`, global excludes and `.repomapignore`, and also skips vendored and build directories, lockfiles, minified and generated files, and anything over 1 MB. Huge fixture trees (`testdata`, `fixtures`, `__fixtures__`, `__snapshots__`, or the first folder below `tests/` such as `tests/cases`, with 1,000 or more files) are deferred: `repomap index` and `map` report how many files were left out, a query that names a path inside one indexes it on demand, and `--include-fixtures` (or `REPOMAP_INCLUDE_FIXTURES=1`) indexes them all. Ordinary tests next to code stay indexed.
2. **Parse.** tree-sitter grammars run with one query per language. The queries capture definitions (with full extents and owners), bare and member calls with their receivers, imports, and `extends`/`implements`. Results are cached per file (mtime + size), so later runs only parse what changed.
3. **Resolve imports.** Language-aware resolvers cover relative paths, `@/` aliases, npm workspaces, Python packages, Go modules, Rust `mod`/`use`/crates, Java and PHP namespaces, C/C++ includes and Ruby `require`.
4. **Resolve calls.** A call binds to a definition in the same file first, then to one in the files it imports, then by package or directory, and finally to a unique global name. Member calls such as `obj.get()` never bind on a generic name alone, and `this.`/`self.` calls stay inside the owning type. Ambiguous calls are left unresolved rather than guessed.
5. **Rank and cluster.** Weighted PageRank over the file graph finds central files, and symbols are ranked by who calls them. Louvain modularity finds modules, which are named after the directory that holds most of their central files.
6. **Chunk and index.** Every function, method and class becomes a chunk, and large classes are split into their members. The rest of each file is split into fixed windows. Each chunk is indexed twice:
   - BM25: tokens split camelCase and snake_case, symbol names are boosted, and path terms count too.
   - An embedding: the chunk's path and code through [potion-code-16M-v2](https://huggingface.co/minishlab/potion-code-16M-v2), a static model distilled from CodeRankEmbed. A static model gives each token a fixed vector, so an embedding is a mean of vectors and the engine can embed code locally on a CPU. The vectors are stored as int8 in the per-file cache. The model downloads once (33 MB); without it, search is keyword-only.
7. **Search.** Three lists are fused by reciprocal rank: symbol-name matches, BM25 and embedding similarity. Identifier-like queries weigh the first two more. Then:
   - Files whose name or folder matches the question are lifted.
   - A file with several matching chunks lifts its best one.
   - Tests, examples, docs and compatibility shims rank lower.
   - Each further chunk from the same file counts less, so results spread over files.
8. **Serve.** The MCP server holds the index in memory. It checks a cheap file fingerprint before each query and rebuilds only when something changed.

## Unsaved buffers (Rust library)

For an editor with an existing single-repository `Index`, keep a linker for one indexed code file. Each replacement takes the **entire** UTF-8 buffer, reparses that file, and returns a read-only graph view. For example, with `index`, a symbol ID `caller`, and the edited `source`:

```rust
let editor = index.edit_graph("src/client.ts")?;
let view = editor.replace(source)?;
for edge in view.outgoing(caller) {
    println!("{}: {}", edge.line, view.symbol(edge.to).name);
}
```

Symbol and file IDs refer to the base index. Use `incoming` and `outgoing` for symbol edges, `dependencies` and `dependents` for file edges. Replacements are relative to the original index, not previous views. Keep other files and resolution settings fixed. On any error (for example a changed import, declaration identity or file membership), discard the view and rebuild from the updated checkout. Search, ranks, impact reports, CLI and MCP still use the indexed revision. Buffer timings exclude editor setup, filesystem refresh and ranking.

## Accuracy notes

repomap resolves calls statically. It does not see dynamic dispatch, reflection, dependency injection or string-based routing, and when a call could mean several definitions it leaves the call out rather than guess. `impact` therefore also lists **importing files**, which catches usage that the call graph misses. Treat call edges as strong hints with a `file:line` you can check, not as proof.
