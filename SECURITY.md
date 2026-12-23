# Security

## Reporting

Report vulnerabilities privately via GitHub Security Advisories on
[SylphxAI/repomap](https://github.com/SylphxAI/repomap/security/advisories/new).
Do not open public issues for sensitive reports.

## Boundary

- Indexing and answering queries send no code, paths or queries anywhere. The
  one network call repomap makes itself is the first `search`, which downloads
  the 33 MB static embedding model once from Hugging Face (`huggingface.co`)
  and caches it; after that repomap is offline. Until the download finishes,
  `search` answers with keywords only. Set `REPOMAP_EMBED=0` to never download
  it. A live `repomap db` connects only to the database you name. The `claude` CLI that `repomap setup` runs has its own network
  use.
- The only subprocess repomap runs is `git` (commit, remote, diff), plus the
  `claude` CLI in `repomap setup`.
- All six MCP tools are read-only. The separate Unix CLI command `edit --apply`
  can replace one verified definition. Preview the request first. Use a private
  checkout and coordinate with other writers because the lock is advisory.
- Protect shared index snapshots as source data. Pin a trusted address, mount
  the file read-only and never change or truncate it while mapped.
- The MCP client connects over stdio. A private Unix socket can share access
  to one checkout, including uncommitted files, with trusted local clients.
- `repomap serve` binds to `127.0.0.1` by default and rejects requests whose
  `Host` header is not a loopback address (DNS-rebinding guard). Binding any
  other address requires a token (`--token`, `REPOMAP_TOKEN`, or a generated
  one printed in the URL). Requests are handled by a fixed worker pool. The API
  is read-only and only reads files that are in the index for the served root.
- `repomap db` reads only catalog metadata, inside read-only transactions or
  read-only connections, and never stores or prints the connection string.
- npm packages are published from GitHub Actions with trusted publishing
  (OIDC) and carry provenance; no long-lived npm token is used.
- `repomap export` embeds file paths, symbol names and line numbers, but no
  source code. Review the file before you publish it for a private repository.
- The parse cache lives in your OS cache directory (`REPOMAP_CACHE_DIR` overrides it) and
  holds symbol names and token counts from your code.
