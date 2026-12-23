# RepoMap 2.0 candidate

## Trust and identity

The six MCP tools are read-only. Use `context` with a task query for a bounded brief or a target for direct navigation. A source anchor carries the repository-relative path, qualified name, kind, inclusive line range, half-open UTF-8 byte range and SHA-256 of the entire file. Byte offsets distinguish siblings on one line. An anchor is valid for one revision of one file. Send previously delivered anchors as `seen` to collapse exact matches. Never mark an omitted body as read.

Writes belong to a separate CLI operation. The caller must supply an anchor, replacement and explicit apply intent. There is no implicit retry or fuzzy relocation. Check syntax and identity again before committing a single file. MCP, the shared socket and the HTTP UI have no edit route. Live database credentials come from a named environment variable.

## Evaluation protocol

Develop on generated fixtures and the designated tuning split only. Keep the released public, large, Study C and Verified panels for regression measurement. Pin the source, binary, model, environment, evaluator, eligibility rules and sampling seed before collecting any new blind repository. Exclude development and historical repositories, forks and duplicate changes. Index strictly at the pre-change parent. Restrict history to ancestors visible there. Never read patch labels in the engine. Preserve raw outputs, costs, failures and exclusions per task. Retire a blind panel permanently after a single evaluation. Any changed candidate needs a fresh panel.

Compare default top ten results on identical inputs. Report first file, any and all files, multi-file all, hunk overlap, exact old hunk boundaries and exact enclosing syntax as separate metrics. Do not score a large enclosing function as an exact patch. Report per-repo and paired aggregate results with uncertainty and all regressions. Record process launch through first complete answer separately from indexing and resident latency. Measure private memory separately from shared pages. Run the same agent, prompt, model, budgets and sandboxed test oracle for all arms. Count every tool round and all context tokens including failed attempts. Scripted examples are functional tests only.

Release requires every accuracy, latency, fleet, agent and delivery bar in the Day-1 blueprint. A draft PR, a passing CI run or a package build alone cannot establish readiness.

## Use a task brief

```sh
repomap context --query "refresh token expiry" --tokens 1600 --json > /tmp/brief.json
jq '[.targets[] | select(.code != null) | .anchor]' /tmp/brief.json > /tmp/anchors.json
repomap context --query "refresh token expiry" --seen /tmp/anchors.json --json
repomap edit < request.json
repomap edit --apply < request.json
repomap impact --changed --json
repomap impact --changed --tests-only --json
```

Supply the exact `anchor` object and a string `replacement` in the request. The replacement must cover one complete captured definition with the same name, owner and kind. Leave adjacent exports, indentation outside the capture and trailing newlines intact. Any edit to that file invalidates the anchor. The response reports whether the requested bytes differ in `changed` and whether the file was written in `applied`. Identical replacements preserve the original inode and return false for both fields. Preview works across platforms. Applying requires Unix, an ordinary single-link file and an exclusive advisory lock. The final rename is atomic. Coordinate with other writers since unrelated editors need not honor advisory locks. Kotlin's parser can adjust input bytes, so the editor rejects Kotlin. Use a clean worktree and review the diff. File modes are preserved. Extended attributes and ACLs are not copied.

A brief estimates one token per four UTF-8 bytes. It can omit bodies to fit. The `seen` field indicates exact prior delivery. History evidence uses up to 128 non-merge commits reachable from the indexed revision. Contract links use literal strings and can be ambiguous. Treat them as leads. The changed gate compares indexed files with Git SHA-1 blobs. It checks a subset of fixed positional signatures in Python, TypeScript, Go and Rust, possible removed calls and literal contracts. Diagnostics cause a nonzero CLI exit in full review mode. Skips, deferred files, dynamic calls and indirect dependencies still need compilation and tests. Test selection returns paths, grouped by repo for workspaces. An empty result warrants the normal suite.

## Interpret search ranges

For a long or multiline issue, search combines the original ranking with title and body matches, declaration specificity and connections to leading files. The weights come from a regularized fit on the separate 300-report development split. No training happens during indexing or querying.

For an edit request or issue report, a uniquely matching line can narrow a hit to its enclosing syntax node. The hit's `start` and `end` are inclusive. The nested `symbol.line` and `symbol.end` still describe the complete declaration. Only a verified declaration anchor from a brief can authorize a replacement. The index records compact statement and predicate ranges during parsing. After source validation, short change requests can include one additional matching site such as a declaration line or a guard. Long reports can include one matching operation. Each site uses one slot in the requested limit. Check the symbol identity when counting distinct targets. An exact statement is an inspection target. It can differ from the lines ultimately changed.

For short change requests, a uniquely named API among the strongest candidates can bring a small set of direct production callers into the results. After the first five files, siblings of the leading paths receive a rank discount. Explicit path and kind filters disable this expansion.

Calls with a known argument count prefer compatible fixed signatures when overloads exist. Unknown signatures remain candidates. Project aliases support JSON comments, trailing commas, a local relative `extends` chain and indexed base URL targets. Runtime module loaders, arbitrary package inheritance and type inference remain outside this resolver.

On unfiltered searches over at least 196,608 fully embedded 256-dimensional chunks, the engine shortlists candidates by sign agreement and reranks them with the original dot product. This can change nearest-neighbor recall. Filtered searches still score eligible vectors directly. The lexical stage skips near-universal terms on large collections when a more selective term is present.

## Mount a base

```sh
repomap index --snapshot /trusted/repomap-store --json
export REPOMAP_BASE=/trusted/repomap-store/ADDRESS.rmb
repomap search "refresh token expiry"
```

Use the returned snapshot path and pin its full address from your own trusted build. The store must be outside the checkout, private and read-only to consumers. Never alter or truncate mounted files. Keep snapshots as private as source code. Use matching binaries, embedding settings and a little-endian host. Local validation receipts use Unix file identity and change timestamps after the first byte check. The publisher verifies the local checkout when exporting. On a fresh consumer, RepoMap verifies the content address and reads local source bytes in parallel. On Unix the walker records directory identities and ignore rules before descent, then checks them again before caching the inventory. A missing observation or changed rule prevents publication. Every reuse checks directory stamps, policy and individual file metadata. Measure the first transferred mount separately from a query following local export. The base stays immutable after edits. The loader overlaps metadata decoding, model startup and filesystem traversal. It loads symbol pages on demand and delays navigation data until needed. For unchanged declaration slots and forwarding imports, mounted overlays and resident refreshes relink only dirty source rows. The engine can reuse ranking when the dependency topology stays fixed. Membership, configuration or namespace changes can still require a full link. Search tables and adjacency lists are reassembled. Inspect `relinked_graph_rows`, `reused_graph_rows` and `reused_ranking` in index JSON. Regenerate snapshots from earlier development builds. Use separate processes for separate base mounts. Unset `REPOMAP_BASE` for local indexing.

## Embed in an agent harness

`repomap setup --harness` prints JSON argument arrays. Run each in the repository directory and substitute the task as one argument without a shell. Attach entry output before the first turn. Attach post-edit review to the next turn and run the full gate before opening a PR. A harness must wire these events itself. Claude-style JSON events on stdin to `repomap hook` support SessionStart, UserPromptSubmit, PostToolUse for edits and PreToolUse for Grep or Glob. The installer only registers Grep and Glob when requested.
