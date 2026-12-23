# Offline SCIP references

Set `REPOMAP_SCIP` to the absolute path of a trusted [SCIP protobuf index](https://github.com/scip-code/scip/blob/main/scip.proto) for one repository. The existing `context` tool and CLI can then show incoming references to a symbol and outgoing references inside its source lines. The same environment variable works when launching the MCP process. RepoMap does not launch a compiler or upload source.

## Prepare the index

Run a SCIP indexer against the same source root that RepoMap opens. Use an immutable checkout while creating the index and its source manifest. Keep the artifact and manifest outside the checkout. If every document contains its exact source in `Document.text`, the manifest is optional.

Most indexers omit source text. For those tools, **generate the manifest in the indexing job, before any edits**. Hashing later changes alongside an old index would mislabel its source. The following example assumes a Git checkout with tracked UTF-8 source files and a completed artifact.

```sh
export REPOMAP_SCIP=/absolute/path/to/index.scip
python3 - <<'PY'
import hashlib, os, pathlib, subprocess
artifact = pathlib.Path(os.environ["REPOMAP_SCIP"])
assert pathlib.Path.cwd().resolve() == pathlib.Path(
    subprocess.check_output(["git", "rev-parse", "--show-toplevel"], text=True).strip()
).resolve()
def checksum(path):
    h = hashlib.sha256()
    with path.open("rb") as source:
        for block in iter(lambda: source.read(1024 * 1024), b""):
            h.update(block)
    return h.hexdigest()
with pathlib.Path(str(artifact) + ".sha256").open("x", encoding="utf-8") as out:
    print(checksum(artifact), artifact.name, sep="  ", file=out)
    for raw in subprocess.check_output(["git", "ls-files", "-z"]).split(b"\0"):
        if not raw or any(c in raw for c in (b"\r", b"\n", b"\\")):
            continue
        name = raw.decode("utf-8")
        path = pathlib.Path(name)
        if path.is_file() and not path.is_symlink():
            print(checksum(path), name, sep="  ", file=out)
PY
repomap context src/service.ts:27 --json
```

The manifest path appends `.sha256` to the artifact path. Each line contains a lowercase SHA-256 digest, two spaces, then a filename. The first line names the artifact basename. Other lines use unique repository-relative paths with forward slashes, without a leading `./`. Include additional generated source files through the same process if needed. Publish a new pair for each build. Use one artifact per process and repository.

## Read a result

- `scip.definition` records the selected declaration. `scip.incoming[].at` records uses of that declaration. Each `scip.outgoing[]` links a `site.at` in the selected symbol's lines to a `definition`. These are line-based source extents. Nested declarations and other declarations on the same line may contribute references. Each direction respects the context result limit.
- Locations use one-based lines and UTF-8 byte columns with an exclusive end column. `roles` preserves SCIP's original bitset. The producer decides what counts as a reference. An import or read can be a reference, so these results remain separate from static call edges and do not change the ranking.
- The process lazily decodes the artifact and retains the latest decoded index. It checks source hashes for both endpoints on each query. A stale or missing source drops the affected site. A stale declaration, unreadable artifact, conflicting manifest or ambiguous definition omits the entire optional field. Ordinary context still works.
- Only nonlocal symbols with one definition, a matching name on the declaration's starting line and single-line identifier spans are supported. External definitions, deferred files, forward declarations and local symbols are excluded. Documents must be regular UTF-8 source files. Unspecified position encoding is accepted only on ASCII lines. Each protobuf document is limited to 64 MiB.
- These checks cover the two source files, not compiler flags, transitive dependency versions or unrelated documents. Regenerate the index after changes to those inputs. The digest manifest verifies consistency with the producer's build, so obtain both files from a trusted source.
