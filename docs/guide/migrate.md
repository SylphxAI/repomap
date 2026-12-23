# Upgrade to RepoMap 2.0.0

Run `repomap --version` to check the CLI. Update with `npm i -g @sylphx/repomap@2.0.0` or `pip install --upgrade sylphx-repomap==2.0.0`. If your editor pins an older version, change its command and restart the server.

## From 1.x

- Keep the six read-only tool names `map`, `search`, `context`, `trace`, `impact` and `db`. Remove the legacy tool-list switch and update old calls using the table below.
- Remove CLI `--focus-lines` and MCP `focus_lines`. Search now handles issue text automatically. Rust callers should replace `Index::search_focused` with `Index::search` and recompile.
- Replace inline database URLs with the name of an environment variable through `--url-env` or `url_env`.
- Allow the first invocation to rebuild incompatible local caches. Republish incompatible [mounted snapshots](/guide/snapshots) with matching binaries and embedding settings.
- Pass `query` to `context` for a [task brief](/guide/surgery). Keep using `target` for direct navigation. Writes require a separate CLI command and explicit consent through `--apply`.

## From Spine or Locus

repomap merges **Spine** (`@sylphx/spine`, architecture graph) and **Locus** (`@sylphx/locus`, formerly `@sylphx/coderag`, BM25 code search).

- `@sylphx/spine`, `@sylphx/locus` and `@sylphx/coderag` are now thin aliases. They install `@sylphx/repomap` and run it, so existing MCP configs keep working.
- RepoMap 2.0 removes the old MCP names. Update saved calls using this table.

| Old | New |
|---|---|
| `architecture_index`, `architecture_status`, `architecture_overview`, `architecture_explain` | `map` |
| `architecture_search`, `codebase_search` | `search` |
| `architecture_path`, `architecture_trace` | `trace` |
| `architecture_impact` | `impact` |
| `architecture_context_pack`, `architecture_evidence`, `find_related` | `context` |

- Answers are now compact text that cites `file:line`. The evidence envelopes are gone. Pass `format: "json"` for structured output.
- Locus's chunks were regex-based. repomap chunks with tree-sitter ASTs and adds symbol-name ranking, so the same queries return whole functions.

To switch, run `npx -y @sylphx/repomap setup` and remove the old `spine` or `locus` entries from your client config.
