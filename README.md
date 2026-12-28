<div align="center">

# RepoMap 2.0

<!-- oneliner --><strong>Local code intelligence for AI agents. Share snapshots, pinpoint edits and check callers before CI.</strong><!-- /oneliner -->

One Rust binary · Six read-only MCP tools · No API key · MIT

```bash
npx -y @sylphx/repomap setup
```

[![npm](https://mark.sylphx.com/npm/v/@sylphx/repomap?color=8aa4ff&label=npm)](https://www.npmjs.com/package/@sylphx/repomap)
[![npm downloads](https://mark.sylphx.com/npm/dm/@sylphx/repomap?color=8aa4ff&label=downloads)](https://www.npmjs.com/package/@sylphx/repomap)
[![CI](https://github.com/SylphxAI/repomap/actions/workflows/ci.yml/badge.svg)](https://github.com/SylphxAI/repomap/actions/workflows/ci.yml)
[![MCP Registry](https://mark.sylphx.com/badge/MCP%20Registry-io.github.SylphxAI%2Frepomap-42d6a4)](https://registry.modelcontextprotocol.io/v0.1/servers/io.github.SylphxAI%2Frepomap/versions/2.0.0)
[![Glama MCP Server Quality Score](https://glama.ai/mcp/servers/SylphxAI/repomap/badges/score.svg)](https://glama.ai/mcp/servers/SylphxAI/repomap)
[![License: MIT](https://mark.sylphx.com/badge/license-MIT-ffb454)](https://github.com/SylphxAI/repomap/blob/main/LICENSE) <!-- repomap:agent-ready -->[![agent-ready 93/100](https://mark.sylphx.com/badge/agent--ready-93%2F100-brightgreen)](https://sylphxai.github.io/repomap/guide/score)<!-- /repomap:agent-ready -->

[**Live demo**](https://sylphxai.github.io/repomap/demo) · [Docs](https://sylphxai.github.io/repomap/) · [Quickstart](https://github.com/SylphxAI/repomap#quickstart) · [Tools](https://github.com/SylphxAI/repomap#what-your-agent-gets) · [Graph UI](https://github.com/SylphxAI/repomap#the-graph-ui) · [Benchmarks](https://sylphxai.github.io/repomap/benchmarks) · [Compare](https://github.com/SylphxAI/repomap#how-it-compares)

[**Release 2.0.0**](https://github.com/SylphxAI/repomap/releases/tag/v2.0.0) · [Upgrade from 1.x](https://sylphxai.github.io/repomap/guide/migrate)

</div>

## What's new in 2.0

**Build one index for many agents.** On Django, 64 processes used **888 MiB of private memory** with a shared snapshot, down from 8,643 MiB on v1.11.0. Each process sees its own checkout’s edits. No shared daemon is required.

**Give an agent a budget and a task.** A single `context` query can return definitions, callers, contracts and test paths. Pass back the anchors for code already seen. Unchanged bodies drop out of the response. A file change invalidates its anchors.

**Check the change before CI.** Preview an AST-anchored replacement, then ask `impact` which callers need work. Only `repomap edit --apply` on Unix writes a definition. A stale file digest stops the edit.

## See it work

Suppose you add a required tax argument to `subtotal`. A caller still passes two arguments. Here is the relevant output from the [two-file walkthrough](https://sylphxai.github.io/repomap/guide/surgery) using the published 2.0.0 CLI.

```console
$ repomap context --query subtotal --tokens 1200 --json | jq -r '.evidence[]'
caller cart.py:4 checkout → subtotal

$ repomap impact --changed
# Impact (HIGH risk)
Changing: function subtotal (prices.py:1)
…
- cart.py:4 arity subtotal expects 3 positional arguments, found 2
```

`repomap impact --changed` also lists changed inputs of literal Rust `include!`, `include_str!` and `include_bytes!` invocations, including binary fixtures and `.sx` files. For example, `tests/data/sample.gz → tests/misc.rs:42 (include_bytes!)` points at the macro name, not the argument. `--json` returns these as `rust_inclusions` (`input`, `file`, one-based `line`, `kind`), sorted and independent of the caller limit. An empty review returns an empty list, not a failed query.

Paths resolve relative to the containing source inside the checkout. RepoMap compares file bytes with the Git base without running a build. These are source references, **not** evidence of active features, runtime calls or failing tests. No expansion of computed paths, symlink traversal or inference from basenames.

The full check exits nonzero on structural findings. `repomap impact --changed --tests-only --json` selects test paths. Run your compiler and tests for dynamic calls and other cases static analysis can miss.

## Quickstart

```bash
npx -y @sylphx/repomap setup --dry-run  # preview editor configuration
npx -y @sylphx/repomap setup            # connect detected clients
npx -y @sylphx/repomap serve            # explore a local graph
```

Install the CLI with `npm i -g @sylphx/repomap`, `pip install sylphx-repomap` or `cargo install --locked sylphx-repomap`. [Standalone binaries and MCP bundles](https://github.com/SylphxAI/repomap/releases/latest) cover macOS and Linux on ARM64 and x64, and Windows x64.

[Claude Code, Codex, Cursor, VS Code and Docker](https://sylphxai.github.io/repomap/guide/setup) · [Agent hooks](https://sylphxai.github.io/repomap/guide/claude-code-hook) · [CLI reference](https://sylphxai.github.io/repomap/reference/cli)

<details>
<summary>Cursor and VS Code installation links and JSON</summary>

<!-- editor-install:start (generated by scripts/editor-install.ts) -->
### Cursor and VS Code, one click

[![Add to Cursor](https://cursor.com/deeplink/mcp-install-dark.svg)](https://cursor.com/en/install-mcp?name=repomap&config=eyJjb21tYW5kIjoibnB4IiwiYXJncyI6WyIteSIsIkBzeWxwaHgvcmVwb21hcCIsIm1jcCJdfQ%3D%3D) · [Install in VS Code](https://insiders.vscode.dev/redirect?url=vscode%3Amcp%2Finstall%3F%257B%2522name%2522%253A%2522repomap%2522%252C%2522command%2522%253A%2522npx%2522%252C%2522args%2522%253A%255B%2522-y%2522%252C%2522%2540sylphx%252Frepomap%2522%252C%2522mcp%2522%255D%257D)

Requires Node 18+. Confirm the install in your editor, open your project, and enable the server. Both links run `npx -y @sylphx/repomap mcp` locally; no API key is needed.

For VS Code from a terminal:

```bash
code --add-mcp '{"name":"repomap","command":"npx","args":["-y","@sylphx/repomap","mcp"]}'
```

Or add the server to `.cursor/mcp.json`:

```json
{
  "mcpServers": {
    "repomap": {
      "command": "npx",
      "args": [
        "-y",
        "@sylphx/repomap",
        "mcp"
      ]
    }
  }
}
```

For `.vscode/mcp.json`, use the VS Code `servers` format:

```json
{
  "servers": {
    "repomap": {
      "type": "stdio",
      "command": "npx",
      "args": [
        "-y",
        "@sylphx/repomap",
        "mcp"
      ]
    }
  }
}
```
<!-- editor-install:end -->

</details>

## How it compares

### Linux release measurements

| Workload | v1.11.0 | 2.0.0 |
|---|---:|---:|
| Private memory across 64 Django processes | 8,643 MiB | **888 MiB** (−89.7%) |
| First local CLI query after preparation | 374.32 ms | **19.02 ms** |
| Warm Django MCP median | 1.906 ms | **1.436 ms** |
| Long Verified issue median | **28.3 ms** | 30.2 ms |

The fast local path uses a [prebuilt, validated snapshot](https://sylphxai.github.io/repomap/guide/snapshots). A fresh consumer took 126–136 ms. Without a mount, 2.0 took 555 ms on first launch. Eight-client shared throughput rose 69.7% on Django and 87.2% on rust-analyzer. The median query took 4.04 ms on 500,000 generated files. [Runs, hardware and limits](https://sylphxai.github.io/repomap/benchmarks#systems)

### SWE-bench Verified

<!-- localization-hero:start -->
<p>One issue-text search found every fix file in the first ten distinct paths for <strong>87.4% of 500 SWE-bench Verified issues</strong>, up from 84.6% with v1.11.0. This measures file retrieval. It does not measure issue resolution.</p>
<img src="https://raw.githubusercontent.com/SylphxAI/repomap/main/docs/public/img/localization.svg" width="720" alt="SWE-bench Verified file retrieval. RepoMap 2.0 found every fix file in ten distinct paths on 87.4% of 500 issues. Full values follow.">
<details><summary>Chart data and scoring</summary>
<table><caption>SWE-bench Verified · all required files retrieved</caption><thead><tr><th scope="col">Method</th><th scope="col">Acc@1</th><th scope="col">Acc@5</th><th scope="col">Acc@10</th></tr></thead><tbody><tr><th scope="row">RepoMap 2.0</th><td>53.6%</td><td>80.6%</td><td>87.4%</td></tr>
<tr><th scope="row">v1.11.0</th><td>48.8%</td><td>76.2%</td><td>84.6%</td></tr>
<tr><th scope="row">Semble</th><td>34.6%</td><td>63.0%</td><td>72.4%</td></tr></tbody></table>
<p>We used 300 separate reports for development. Verified is a historical regression suite. Each method searched each issue at its base commit. Repeated paths count once. Restricting 2.0 to ten raw hits gives 435/500.</p>
<p><a href="https://sylphxai.github.io/repomap/benchmarks#file-localization">Method and limitations</a> · <a href="https://github.com/SylphxAI/repomap/actions/runs/51440667035">Release replay at 640456a</a> · <a href="https://github.com/SylphxAI/repomap/tree/main/bench/release-2.0">Per-issue ranks and replay code</a></p>
</details>
<!-- localization-hero:end -->

### Blind localization on 24 other repositories

| Engine | First file /120 | All files /120 | Multi-file /72 | Overlap /120 | Exact /120 |
|---|---:|---:|---:|---:|---:|
| RepoMap 2.0.0 | 64 | 74 | 38 | **56** | 3 |
| RepoMap 1.11.0 | 64 | 71 | 36 | 52 | 0 |
| Semble 0.9.2 | **69** | **78** | **40** | 49 | 0 |
| SpannerCG MCP | 31 | 56 | 32 | 13 | **8** |

[Study D](https://sylphxai.github.io/repomap/benchmarks#study-d) used 120 commit subjects. Semble found more complete file sets in ten distinct paths. RepoMap overlapped more edits in ten raw hits. SpannerCG matched more exact boundaries. On macOS, warm 100-hit searches were slower than v1 (3.61 vs 2.55 ms).

### Agent editing on 12 two-file tasks

| Qwen2.5-Coder-7B | Total tokens | Model calls | First patch passed | Solved |
|---|---:|---:|---:|---:|
| rg/cat | 29,484 | 31 | 2 | 3 |
| v1.11.0 | 18,009 | 28 | 4 | 4 |
| 2.0 candidate, primary JSON | 15,527 | 30 | 3 | 3 |
| Same candidate, text repeat | 12,365 | 24 | 6 | 7 |

The primary run solved fewer tasks than v1. The text repeat used **58.1% fewer tokens** than rg/cat on the same tasks. Presentation changed after the first results. [Experiment design and caveats](https://sylphxai.github.io/repomap/benchmarks#agent-editing) · [Recompute the tables](https://github.com/SylphxAI/repomap/tree/main/bench/release-2.0)

## What your agent gets

<!-- tools:start (generated by `repomap tools`; CI checks it) -->
Six tools, each with an obvious job:

| Tool | Ask it | Returns |
|---|---|---|
| `map` | "Give me the lay of the land" / `focus: "src/server"` | Modules, central files, key symbols, entry points; an outline with line numbers when focused |
| `search` | `"where are failed requests retried"`, `"parseConfig"` | Ranked `file:line` ranges (functions, methods, classes) by keywords, names and meaning, with the matching lines |
| `context` | `query: refresh token expiry` or `target: SessionStore.refresh` | Exact definitions, callers, contracts and tests for a task, or a detailed symbol view |
| `trace` | `from: handleRequest, to: db.query` | Shortest call path, or the call tree above/below a symbol |
| `impact` | `target: verifyToken` or `changed: true` | Risk level, callers by depth, importing files, modules, tests to run |
| `db` | `table: users`, or `url_env: DATABASE_URL` for a live database | Tables, keys, indexes, and the code (`file:line`) that queries each table |
<!-- tools:end -->

[Tool arguments](https://sylphxai.github.io/repomap/reference/tools) · [Database access](https://sylphxai.github.io/repomap/guide/database) · [Agent-readiness score](https://sylphxai.github.io/repomap/guide/score)

## The graph UI

<img src="https://raw.githubusercontent.com/SylphxAI/repomap/main/docs/public/img/demo.gif" alt="repomap demo: the map of excalidraw, searching restoreElements, its code and callers, then the impact of changing it" width="100%">

<sub>Excalidraw walkthrough: find a symbol, inspect its code and callers, then see what depends on its file. <a href="https://sylphxai.github.io/repomap/demo">Try it in your browser</a>, no install needed.</sub>

Use `repomap serve` to explore a checkout or `repomap export` to save a standalone HTML map. [Graph UI guide](https://sylphxai.github.io/repomap/guide/ui)

## Languages

Parsed with tree-sitter for symbols, calls, imports and inheritance: **TypeScript, TSX, JavaScript, Python, Go, Rust, Java, Kotlin, Swift, C, C++, C#, Ruby, PHP.**
Search also covers Markdown, YAML, TOML, JSON, SQL, shell, Protobuf, GraphQL, HTML/CSS, Vue, Svelte, Scala and more.

## Upgrading

The six MCP names stay read-only. Remove legacy `architecture_*`, `codebase_search`, `find_related` and `focus_lines` from saved calls. Incompatible local caches rebuild automatically. Republish older mounted snapshots. [Migration guide](https://sylphxai.github.io/repomap/guide/migrate)

## Privacy

Source analysis runs locally. Search downloads an embedding model once unless you set `REPOMAP_EMBED=0` for keyword search. Keep snapshots private and review what your client passes on to its model. Live database inspection is read-only and accepts credentials via a named environment variable. [Report a vulnerability](https://github.com/SylphxAI/repomap/blob/main/SECURITY.md)

## Contributing

```bash
cargo test --workspace          # engine + CLI tests
bun install && bun run build:ui # rebuild the UI bundle (ui/ -> crates/repomap/assets/)
cargo run -p sylphx-repomap -- serve .
```

Issues and PRs are welcome, and new language support is especially useful: add a grammar and a query in `crates/repomap-core/src/lang.rs`.

## Also from Sylphx

Built by [Sylphx](https://sylphx.com).

<!-- generated:also-from -->
- [**anymd**](https://anymd.sylphx.com/): Any file (PDF, Word, PowerPoint, Excel, EPUB, HTML, images) to clean Markdown for AI agents.
- [**lockdocs**](https://lockdocs.sylphx.com/): Exact-version library docs from your lockfile. Local, offline, no rate limits.
- [**skills**](https://github.com/SylphxAI/skills): Battle-tested agent skills for Claude Code and Codex, installed in one command.
- [**readme-mark**](https://github.com/SylphxAI/readme-mark): Beautiful README images from one URL: banners, badges, icons and stats cards.

More from Sylphx: https://sylphx.com/open-source
<!-- /generated:also-from -->

## Support

Questions, a bug, or a team rollout? Email [hi@sylphx.com](mailto:hi@sylphx.com) or [open an issue](https://github.com/SylphxAI/repomap/issues).

---

MIT licence. © Sylphx Limited, registered in England and Wales, company no. 16438428. Registered office: 128 City Road, London EC1V 2NX, United Kingdom. Email [hi@sylphx.com](mailto:hi@sylphx.com). [Privacy](https://sylphx.com/legal/privacy) · [Terms](https://sylphx.com/legal/terms) · [sylphx.com](https://sylphx.com)
