# repomap

repomap gives AI agents a map of a codebase (code graph, search, call paths,
change impact) as one local Rust binary that needs no API key. The goal is
answers that are correct, fast, and cost few tokens. Docs:
https://sylphxai.github.io/repomap/. Formerly Spine, Locus and CodeRAG; those
npm packages are thin aliases.

## Layout

- `crates/repomap-core`: parsing, graph, ranking and the queries
- `crates/repomap`: the binary (CLI, MCP stdio server, `serve`, `export`, `setup`)
- `ui/`: graph UI source; `bun run build:ui` writes `crates/repomap/assets/`,
  which is committed so cargo builds need no JS toolchain
- `packages/`: npm launcher, native binaries, aliases
- `docs/`: VitePress site; `bench/` and `scripts/`: benchmarks and tooling
- `brand/`: the brand home; `brand/README.md` explains the pinned shared generator ([usage](brand/README.md))

## Rules and their reasons

- The MCP surface stays six tools (`map`, `search`, `context`, `trace`,
  `impact`, `db`): agents pay context for every tool definition. Legacy names are removed in 2.0. Writes are CLI-only.
- Public copy has one source, `brand.json` plus `repomap tools`; edit it and run
  `bun scripts/copy.ts --write` rather than the generated README, docs and
  manifest fields, because CI diffs them.
- Set versions with `bun scripts/set-version.ts X.Y.Z && cargo update -w`; the
  manifests must agree. Merging a new version publishes through `release.yml`.
- New language: a grammar crate plus a query in
  `crates/repomap-core/src/lang.rs` (capture conventions at the top), and a case
  in the `parse.rs` tests.
- Live database connections stay read-only and never store or print the
  connection string: users point repomap at production schemas.

## How a result is judged

- `cargo test -p sylphx-repomap-core`, then `cargo test --workspace`; CI runs the same
  plus the smoke test (CLI, export, MCP over stdio, hook, npm launcher) and
  `bun run docs:build`.
- Benchmarks run in CI (`bench.yml`, `bench-localization.yml`), not locally;
  search quality is NDCG@10 and localization is Acc@k, documented in
  `docs/benchmarks.md`. A change to ranking must not lower them.

## Agent-Native Verification & Immune System

Apply shared skills `agent-native-velocity`, `agent-native-verification`,
`agent-native-immune-system`, and `frontier-transcendence`:

- **Sacred Public Surface Budget**: Keep the MCP surface strictly at 6 tools
  (`map`, `search`, `context`, `trace`, `impact`, `db`) — no Franken-tool bloat.
- **90/10 Anti-Unit-Test-Bloat**: Keep permanent tests focused on language/SCIP
  conformance, read-only DB security refusals (F4), and real CLI/MCP/stdio E2E
  journeys (currently 11.2% Rust test files, 0 mock crates). Prefer property
  invariants and differential NDCG@10 / Acc@k oracles (F1/F5) over point mocks.
- **Fail-Closed & Zero Skips (F7)**: Maintain `0` `#[ignore]` (locked by
  `.github/ignored-tests.json`) and `0` `.skip()`/`.todo()`. Never swallow gate
  errors (`continue-on-error: true` allowed solely on diagnostic uploads).
- **CI Queue Isolation (F9)**: Keep `cancel-in-progress: ${{ github.event_name == 'pull_request' }}`
  and route `merge_group` `ci-ok` to `sylphx-linux-control-merge`.
