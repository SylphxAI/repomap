# CLI

[2.0 surgical workflow](/guide/surgery) · [Share a snapshot across checkouts](/guide/snapshots) · [Upgrade notes](/guide/migrate)

```text
repomap setup [--client a,b] [--claude-hooks] [--dry-run] [--remove]
                                                     configure MCP clients (+ Claude Code hook)
repomap serve [dir] [--port 7878] [--host 127.0.0.1] [--no-open]
repomap export [dir] [--out repomap.html] [--json]    self-contained HTML (or graph JSON)
repomap map [focus-dir] [-C root] [--limit N] [--tokens N] [--json]
repomap search <query…> [--path P] [--kind K] [--limit N] [--json]
repomap context <target> [--code-lines N] [--json]
repomap trace <from> [to] [--callers] [--depth N] [--json]
repomap impact [target…] [--changed] [--base REF] [--depth N] [--json]
repomap impact --go-tests [-C module-root] [--base REF] [--json]
repomap impact --oracle [--sites] [-C root] <path:line#name | --batch>
repomap setup --harness
repomap context --query TASK [--seen anchors.json] [--tokens N] [--json]
repomap context --live --query TASK [--buffer RELPATH] [--limit N] [--json]
repomap edit [--apply] < request.json
repomap impact --changed [--tests-only] [--json]
repomap index [dir] --snapshot DIR --json
repomap db [table] [--url-env VAR] [--serve|--out f.html] [--json]
repomap score [dir] [--json] [--min N] [--update-readme README.md [--insert]]
repomap index [dir] [--no-cache] [--json]            build and print timings

repomap share --root dir --socket file                one shared index on Unix
repomap mcp --socket file                            connect a client over stdio
repomap mcp [--root dir]                             MCP server on stdio
repomap hook                                         Claude Code PreToolUse hook (reads JSON on stdin)
repomap version
```

Use `repomap impact --changed --tests-only --json` for candidate test files. In Python test directories, impact follows imports through helper modules to files with conventional test names or test functions. Custom discovery and dynamic imports can require additional tests. An empty list does not mean the change is safe.

Use `repomap search "$(cat issue.txt)"` for a bug report. When the trimmed query spans multiple lines or exceeds 128 bytes, search automatically prioritizes reported locations, calls and title words within each file. A uniquely supported syntax node can narrow the displayed lines. The symbol still identifies the full declaration for edits.

Any command accepts `--include-fixtures` (or `REPOMAP_INCLUDE_FIXTURES=1`) to index huge fixture trees (`tests/cases`, `testdata`, `fixtures`, `__fixtures__`, `__snapshots__` with 1,000+ files, under 10% named like tests), which are deferred by default. A target or `--path` inside one indexes it on demand; results say how many files were not analysed.

`map --tokens N` caps the map at about N tokens (estimated as 4 characters per token). It includes modules, central files and symbols in rank order and drops the lowest-ranked first (outline symbols, then key symbols, files and modules), ending with a line that says what was omitted. The MCP `map` tool takes the same `tokens` argument. Without it the map is not budgeted.

`--workspace a,b` (or a `repomap.workspace.toml`) names several repository roots for the query commands. `map`, `search`, `context`, `trace` and `impact` join across them; `db` answers once per repository. It is free and needs no licence.

`-C/--root` sets the repository for the query commands (the default is the current directory). With no arguments, and stdin not a terminal, `repomap` runs the MCP server.

## Ask about a definition

```sh
repomap impact --oracle -C . 'src/api.ts:12#send'
repomap impact --oracle --sites -C . 'src/api.ts:12#send'
printf '%s\n' 'src/api.ts:12#send' 'src/api.ts:34#receive' | repomap impact --oracle --batch
```

Use a path relative to the root (with `/` separators), the first line of the declaration (starting at 1) and its simple name. The reply is JSON: `target`, number of indexed `files`, direct `callers`, `implementors` and affected `tests`. Lists are sorted and contain no duplicates. Calls outside functions use `path:1#<module>`. An unknown or ambiguous definition returns an `error` object.

Add `--sites` for the lines that directly reference the definition instead of enclosing callers, implementors and tests. The JSON contains `target`, `files` and `sites` (for example, `[{"path":"src/client.ts","line":42}]`). Lines start at 1. Each path and line appears once, sorted by path then line. Use this to narrow a read, not as an edit script: two calls on one line share a location, some formats only identify the containing declaration, and the graph can miss or misresolve references.

Use `--batch` for repeated queries. Send one plain target per line on stdin and read one JSON line per answer. The first request pays for the scan. Restart after edits: the graph stays fixed until EOF. This mode scans one root without a compiler, network, model or persistent cache. It accepts only `-C` or `--root`, `--batch`, `--sites` and the optional `--json`, not the regular impact filters or workspace options.

Tests are files reached through callers, not commands or proof that other tests can safely be skipped. Dynamic dispatch, generated code and custom test discovery can change the result. For language coverage, exclusions and measured accuracy see the [oracle benchmarks](https://github.com/SylphxAI/repomap/tree/main/bench/oracle).

### Go test plans

Run `repomap impact --go-tests` at a Git-tracked Go module root after editing a function or method body. It compares files on disk (including staged edits) to a local revision, default `HEAD`. It reads Git objects and Go source locally without starting Go, downloading a model, writing an index or running project code. Output is always JSON:

```json
{"scope":"selected","reason":"references to changed Go declarations","advisory":true,"commands":[["go","test","-count=1","-json","-run","^(TestDecode|TestRoundTrip)$","."]]}
```

Run each `commands` entry directly as argv, **not shell text**, in the same trusted module with an unchanged working tree and locally available dependencies. For example, in Python:

```python
import json, subprocess
plan = json.loads(subprocess.check_output(["repomap", "impact", "--go-tests"]))
for argv in plan["commands"]:
    subprocess.run(argv, check=True)
```

The native runner emits JSON events including the actual test names. Check for execution, not just a successful exit. Treat errors, missing tests and empty runs as unresolved. A `full` plan includes a reason and `go test -count=1 -json ./...`, for example on a missing base, new Go file, signature edit, ambiguous test name or no named match. This covers the current module, not other modules in a workspace.

Selection follows possible references by name across the module, including callbacks, selectors and external test packages. It can include unrelated namesakes, examples and fuzz seeds. It is not type checking or coverage: reflection, implicit dispatch, build configuration, non-Go inputs, generated code and shared state can hide dependencies. Only use it for early feedback on Go source edits, never to skip required CI.


## Search with an unsaved file

```sh
repomap context --live --query 'refund invoice' --buffer src/store.ts --json < /tmp/unsaved.ts
```

For repeated edits keep `repomap mcp --root DIR` running. Pass these arguments
on the existing `context` tool:

```json
{
  "live": true, "query": "refund invoice", "format": "json", "limit": 10,
  "buffer": {"path": "src/store.ts", "source": "export function refundInvoice() {}"}
}
```

`buffer` is optional. Supply the complete UTF-8 text (up to 1,000,000 bytes)
for one indexed file, using its root-relative path with `/` separators. Only
that request sees the replacement. Nothing is written to the source file.
Live queries use one root, ignore workspace discovery and take `limit` (1–100,
default 10) instead of `tokens` or `seen`.

Each ranked hit has a `file` and a one-based `start` line. `uses` points to
possible dependencies and `impact` to possible consumers (up to three each).
The relation's `line` is in the consumer. These are direct static candidates,
not proof of runtime calls: a name needs one owning file within its scope.
Evidence includes JS/TS calls, Go calls into C in the same directory and
matching HTTP or SQL contracts. Ambiguity and bounded graph traversal can
omit edges. Use regular `impact` for transitive analysis.

The first live query builds a file-level index. MCP reuses it and reparses
only the submitted buffer until it observes a disk change or the embedding
model arrives. Watch notifications are asynchronous. Without a watcher, and
on the one-shot CLI, each request builds from disk. `semantic` indicates
whether the query used the local model; set `REPOMAP_EMBED=0` to disable it.

## Share one index on Unix

Start the server in a terminal. Use a short socket path under a directory
owned by your account with mode 0700. Keep the socket outside your repository.

```sh
dir=$(mktemp -d /tmp/repomap.XXXXXXXX)
echo "$dir/mcp.sock"
repomap share --root "$PWD" --socket "$dir/mcp.sock"
```

Use `repomap mcp --socket /path/printed/above` as each agent's stdio
command, replacing the last argument with the printed socket path.
Ctrl-C stops the server and removes the socket. After a crash, choose a
fresh private directory. Existing sockets are never overwritten on startup.

One server shares a live in-memory index across up to 64 connections. The
server chooses the repository, embedding settings, fixture policy and optional
[SCIP references](./scip.md). Clients keep independent MCP sessions. All
clients must be trusted to read the entire checkout, including uncommitted
changes and any deferred fixtures that another client loads. Use separate
servers for different worktrees. The server only accepts connections from
the same OS account. It ignores MCP client roots and workspace configuration,
rejects requests for other roots and does not allow live database connections.
The ordinary stdio server remains available for multi-repo and live DB queries.

The 64-connection limit counts sessions. The server queues excess tool calls
based on the CPUs available to it. A single search on a large index can use
multiple workers. When large searches overlap, each new search runs its scans
on the thread handling that request.

## Search and calls

Search promotes a single matching declaration for names such as
`Reader.load`, `Reader::load()` or `definition of set_mode`. It respects
path and kind filters. Overloaded names fall back to hybrid search.
Set `REPOMAP_EXACT_SYMBOLS=0` to disable this promotion. Short descriptions
can receive up to 4% extra weight for matching more terms in one chunk.
A single line of up to 128 UTF-8 bytes uses a separate hybrid ranking
profile. With up to 20,000 chunks it favors the query embedding. Larger
indexes use a flatter reciprocal-rank curve to combine multiple sources
of evidence. A close match to a filename, ordered name parts or the
spelling of a declaration can break a tie. Set `REPOMAP_FIRST=0` to turn
off these adjustments.

On longer or multiline reports, search keeps the first result and uses
imports and calls among matching files to reorder other candidates. It
reduces the weight of auxiliary files unless the report names them or asks
for related material. This uses only files already selected by the query.
`REPOMAP_TUNE=issue=0` disables this adjustment. The experimental profiles
`issue=1`, `issue=2` and `issue=3` respectively apply the auxiliary-file
rule alone, add a smaller graph boost, or use the default graph boost.

For Python, JS, TS and Go, call tracing uses static imports and local bindings.
Search centrality and module clustering keep the broader name-based graph.
A change to a parameter binding can therefore affect callers without changing
the rank of unrelated search results.
JavaScript and TypeScript also follow explicit re-exports through intermediate
modules. Dynamic dispatch, conditional reassignments and ambiguous exports can produce
missing or incorrect edges. `REPOMAP_BINDINGS=0` switches to the previous
name-based heuristic for diagnosis. Explicit Protobuf imports and Go
`go_package` identities link workspace repositories at file level.

## File updates and caches

Long-lived servers use filesystem notifications to recheck files on the next
request. An on-demand scan after 1.5 seconds covers missed notifications.
A change can require rebuilding the graph. RepoMap rebuilds incompatible local cache entries automatically on the next build.
Republish incompatible mounted snapshots with the current binary. With at least 100 candidate files, repomap also
caches a graph snapshot by default. Set `REPOMAP_GRAPH_CACHE=1` to enable
snapshots on smaller repositories or `REPOMAP_GRAPH_CACHE=0` to skip them.
Setting `REPOMAP_BINDINGS` to any value disables graph snapshots.
`index --no-cache` skips both caches.
Keep cache directories private, since they contain derived repository data.

## Star reminder

After the fifth successful interactive query run (`map`, `search`, `context`, `trace`, `impact`, `index`, `score`, `db`, `export`), repomap prints one line to stderr asking for a GitHub star, then never again. The run counter is the `star-hint` file in `REPOMAP_CACHE_DIR` when set, else `<user cache dir>/repomap` (or the temporary cache fallback). The hint and cache-root selection come from `sylphx-mcp-kit`. It stays silent for the MCP server and the hook, with `--json`, when stderr is not a terminal, and when `CI` is set. Set `REPOMAP_NO_STAR_HINT=1` to turn it off.
