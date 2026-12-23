# Share one index across agents

RepoMap 2.0 lets separate CLI and MCP processes share immutable index pages while reading changes from their own working trees. Use this when agents start from the same revision and can access the same trusted file.

| Workflow | Choose | Working tree |
|---|---|---|
| One developer | Normal local cache | One checkout |
| Many clients reading the same checkout | [Unix socket](/reference/cli#share-one-index-on-unix) | Everyone sees the same uncommitted files |
| Agents editing independently | One mounted snapshot and separate processes | Each sees its own checkout and overlay |

## Publish once

Use a clean checkout at a known commit. The example assumes a POSIX shell and jq. Keep the store outside the checkout and private. Use a persistent path in CI.

```sh
umask 077
store=$(mktemp -d)
repomap index --snapshot "$store" --json > "$store/build.json"
base=$(jq -er '.snapshot' "$store/build.json")
printf '%s\n' "$base"
```

Record the commit, full content address, binary version and embedding settings. Transfer the returned `.rmb` file through a trusted channel and mount it read-only for consumers. Preserve the address in its filename. Never modify or truncate a mounted file. Treat it as sensitive source data.

## Mount from each checkout

For a local test, keep the same shell. On another machine, set `base` to the absolute path of the mounted file. Pin its address from your own build. Use matching binaries and embedding settings on little-endian hosts.

```sh
export REPOMAP_BASE="$base"
repomap index --json | jq '{files, relinked_graph_rows, reused_graph_rows, reused_ranking}'
repomap search "where is checkout calculated" --limit 5
```

For MCP, pass the same `REPOMAP_BASE` environment variable to the server process and start `repomap mcp --root "$PWD"`. Give each checkout its own process. Set `REPOMAP_EMBED=0` on both publisher and consumer for keyword-only use. To return to normal local indexing, run `unset REPOMAP_BASE` and restart any long-lived servers.

## What changes after an edit?

The OS can share memory-mapped vector and posting pages for processes reading the same file on the same host. Symbol pages load on demand. Copying a file to another machine saves indexing work but does not share physical RAM across hosts.

A local overlay tracks changed files. With stable declaration slots and forwarding imports, the engine relinks affected graph rows. It can reuse ranking when the topology stays fixed. Membership, configuration and namespace changes can still force a full link. Retrieval tables and adjacency lists are reassembled.

Edit a definition, run `repomap index --json` again and compare the reuse counters. Then run `repomap impact --changed --json` in the edited checkout. The other agent’s checkout and the base remain unchanged.

## Budget for the first mount

The publisher validates the checkout while exporting. A fresh consumer verifies the address and reads local source bytes. Unix validation receipts use file identity and change timestamps. Reuse still checks file metadata, directory stamps and ignore policy.

On the [Linux Django trial](/benchmarks#systems), the first launch after a local export took **19.02 ms**. Empty-cache consumers took **126–136 ms**. Budget for validation when mounting a transferred snapshot. Rebuild an incompatible snapshot with the current binary and model settings.
