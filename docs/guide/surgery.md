# Check a two-file edit with RepoMap 2.0

A checkout function passes two arguments to `subtotal`. Add a required tax argument and see how RepoMap identifies the caller that needs to change. This example uses the released 2.0.0 CLI, Git, a POSIX shell and [jq](https://jqlang.org/). The six MCP tools can read the same code. Only the CLI can apply a replacement.

## Make a disposable checkout

```sh
lab=$(mktemp -d)
mkdir "$lab/shop"
cd "$lab/shop"
git init -q
printf 'def subtotal(price, count):\n    return price * count\n' > prices.py
printf 'from prices import subtotal\n\ndef checkout():\n    return subtotal(9, 2)\n' > cart.py
git add prices.py cart.py
git -c user.name=Example -c user.email=example@example.invalid commit -qm initial
unset REPOMAP_BASE
export REPOMAP_EMBED=0
```

Keyword search keeps this example offline. The JSON files below stay outside the repository.

## Use a task brief

```sh
repomap context --query subtotal --tokens 1200 --json > "$lab/brief.json"
jq -r '.evidence[]' "$lab/brief.json"
```

```text
caller cart.py:4 checkout → subtotal
```

A brief can include ranked definitions, callers, test paths and contract evidence. The budget estimates one token per four UTF-8 bytes. Check `omitted` and `deferred_files` before assuming coverage. Treat literal contracts and co-change history as leads. History considers up to 128 reachable non-merge commits.

An anchor includes the path, qualified name, kind, inclusive lines, half-open UTF-8 byte range and whole-file SHA-256. Save only anchors whose bodies you actually received.

```sh
jq '[.targets[] | select(.code != null) | .anchor]' "$lab/brief.json" > "$lab/seen.json"
repomap context --query subtotal --tokens 1200 --seen "$lab/seen.json" --json
```

The unchanged target now has `seen: true` and no repeated body. A change anywhere in that file invalidates the anchor. With [MCP context](/reference/tools#context), send the array itself as `seen`.

## Preview and apply

```sh
jq -e '.targets[] | select(.anchor.path == "prices.py" and .anchor.name == "subtotal") |
  {anchor, replacement: "def subtotal(price, count, tax):\n    return price * count + tax"}' \
  "$lab/brief.json" > "$lab/request.json"
repomap edit < "$lab/request.json"
```

Preview reports `changed: true` and `applied: false`. Review the definition. To make the change in this disposable checkout on Unix, run the next block.

```sh
repomap edit --apply < "$lab/request.json"
git diff -- prices.py
```

The CLI validates syntax and the definition’s name, owner, kind, byte range and file digest. Keep adjacent exports, indentation outside the capture and trailing newlines intact. A stale request fails with `stale or unknown anchor`. Refresh the brief and review the new definition before trying again.

::: warning Write boundary
Preview works across platforms. Apply needs Unix and an ordinary single-link file. The CLI uses an advisory lock and atomic rename. Coordinate with editors that can ignore locks. Permissions are preserved but ACLs and extended attributes are not copied. Kotlin edits are rejected because parsing can adjust input bytes.
:::

## Check the caller

```sh
repomap impact --changed
```

The full review exits with status 1 for this mismatch. It includes the following diagnostic.

```text
- cart.py:4 arity subtotal expects 3 positional arguments, found 2
```

Fix the caller, then check both the review and the selected test paths.

```sh
printf 'from prices import subtotal\n\ndef checkout():\n    return subtotal(9, 2, 0)\n' > cart.py
repomap impact --changed --json
repomap impact --changed --tests-only --json
```

This fixture has no tests, so the last command returns `[]`. Run your ordinary suite when selection is empty. Use the full review for diagnostics. Test selection alone is not a verification gate.

The checker compares indexed files to Git SHA-1 blobs. It covers some fixed positional signatures in Python, TypeScript, Go and Rust, possible removed calls and literal contracts. Check skipped and deferred files. Dynamic calls and indirect dependencies still need compilation and tests.

## Review a Python signature change on main

The full `impact --changed` review also checks direct calls to edited, undecorated Python module functions, including calls through imports. For example, rename `count` to `quantity` in `subtotal`. A call to `subtotal(9, count=2)` now gets an unexpected keyword diagnostic, while `subtotal(9, 2)` still binds. The review checks current arguments against both the base and edited signatures, not argument types or the old caller text. It accounts for defaults, `/`, `*`, variadic parameters and explicit keywords without running project code.

In `--json`, inspect `verification`:

- `diagnostics` includes new `binding` and `arity` failures. Each resolved Python site has a file, line and one-based UTF-8 byte column. The detail names the function, conflict and definition location. The full CLI returns 1 for diagnostics.
- `python_calls` lists other checked sites: `valid` against the edited signature, or `preexisting` if the same arguments would fail both signatures. This doesn't assert that the call existed at the base revision.
- `incomplete` identifies skipped evidence such as unpacked arguments, ambiguous names, indirect references and decorated signatures. It prevents a low-risk verdict but isn't itself a confirmed break. Empty optional lists are omitted.

Exit 0 isn't proof of compatibility. Check skipped and deferred coverage. Resolution uses indexed paths and lexical names, not runtime import paths, control flow, monkey-patching or dynamic dispatch. Methods and nested definitions aren't covered by this binding comparison. Graph callers are leads, not a list of failures.

## Mount a base

For independent agents, [publish a shared snapshot](/guide/snapshots) and mount the same file in each checkout. Use the same embedding settings on both ends.

## Interpret search ranges

For a long or multiline issue, search combines the original ranking with title and body matches, declaration specificity and connections to leading files. The weights come from a regularized fit on the separate 300-report development split. No training happens during indexing or querying.

For an edit request or issue report, a uniquely matching line can narrow a hit to its enclosing syntax node. The hit's `start` and `end` are inclusive. The nested `symbol.line` and `symbol.end` still describe the complete declaration. Only a verified declaration anchor from a brief can authorize a replacement. The index records compact statement and predicate ranges during parsing. After source validation, short change requests can include one additional matching site such as a declaration line or a guard. Long reports can include one matching operation. Each site uses one slot in the requested limit. Check the symbol identity when counting distinct targets. An exact statement is an inspection target. It can differ from the lines ultimately changed.

For short change requests, a uniquely named API among the strongest candidates can bring a small set of direct production callers into the results. After the first five files, siblings of the leading paths receive a rank discount. Explicit path and kind filters disable this expansion.

Calls with a known argument count prefer compatible fixed signatures when overloads exist. Unknown signatures remain candidates. Project aliases support JSON comments, trailing commas, a local relative `extends` chain and indexed base URL targets. Runtime module loaders, arbitrary package inheritance and type inference remain outside this resolver.

On unfiltered searches over at least 196,608 fully embedded 256-dimensional chunks, the engine shortlists candidates by sign agreement and reranks them with the original dot product. This can change nearest-neighbor recall. Filtered searches still score eligible vectors directly. The lexical stage skips near-universal terms on large collections when a more selective term is present.

## Embed in an agent harness

`repomap setup --harness` prints JSON argument arrays. Run each in the repository directory and substitute the task as one argument without a shell. Attach entry output before the first turn. Attach post-edit review to the next turn and run the full gate before opening a PR. A harness must wire these events itself. Claude-style JSON events on stdin to `repomap hook` support SessionStart, UserPromptSubmit, PostToolUse for edits and PreToolUse for Grep or Glob. The installer only registers Grep and Glob when requested.

## Review a Rust enum addition

From 2.2, run `repomap impact --changed --json` against a known-good Git base after adding a variant. For example, adding `Idle` to `State` can produce this entry in `verification.diagnostics`:

```json
{"file":"src/view.rs","line":8,"column":5,"kind":"rust_missing_variant","detail":"State::Idle"}
```

The line and UTF-8 byte column are one-based and point to `match` in the current file. A finding makes the full check exit 1. Add an arm and run the same command again. `verification.rust_matches` lists covered sites, including unguarded catch-alls. A guard alone cannot cover the new variant. Check `verification.incomplete` for `rust_variant_unresolved`, including edits without resolved sites. Missing evidence is not a clean bill of health.

This is a source-only check of outer constructors in indexed Rust files. It assumes the old arms were exhaustive, follows local imports and type aliases, and does not run Cargo, infer arbitrary types, expand macros or select build features. Configuration-dependent code, generated matches, nested patterns, re-exports and simultaneous changes to old arms can leave gaps. Run your normal compiler checks for the target you ship.
