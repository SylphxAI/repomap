# Independent TypeScript call truth

From the repository root, run the following in Bash with Node 22, npm, curl
and tar. Start with the three temporary directories absent. The archives are
pinned to date-fns v4.1.0 and Remeda v2.21.1; neither package is built or
executed. All dependencies and generated data stay outside the checkout.

```bash
set -euo pipefail
date_rev=313b902b9a72c64501074db9bc2b9897d2db5140
remeda_rev=28f447a7805e8f67c7aaaba6c740065e34358bf2
mkdir /tmp/ts-compiler /tmp/ts-date-fns /tmp/ts-remeda
npm install --cache /tmp/ts-compiler/cache --prefix /tmp/ts-compiler \
  --ignore-scripts --no-audit --no-fund --save-exact typescript@5.9.3
export NODE_PATH=/tmp/ts-compiler/node_modules
curl -fsSL --retry 2 "https://codeload.github.com/date-fns/date-fns/tar.gz/$date_rev" \
  | tar xz --strip-components=1 -C /tmp/ts-date-fns
curl -fsSL --retry 2 "https://codeload.github.com/remeda/remeda/tar.gz/$remeda_rev" \
  | tar xz --strip-components=1 -C /tmp/ts-remeda
node bench/oracle/ts/truth.cjs /tmp/ts-date-fns/src date-fns "$date_rev" \
  > /tmp/ts-date-fns.json
node bench/oracle/ts/truth.cjs /tmp/ts-remeda/packages/remeda/src remeda "$remeda_rev" \
  > /tmp/ts-remeda.json
```

Pair each JSON with the **source root** supplied to the script, not the
archive root. The output is one `{repo, revision, queries}` object with a
`{target, callers, tests}` row per module-level function implementation,
including non-exported functions, directly bound function expressions and
arrows, test helpers and definitions with no inbound calls. A declaration's
first line identifies it; overload signatures and references to existing
functions (including factory calls) are not separate implementations.

The TypeScript checker resolves `CallExpression` nodes using bundler module
resolution (both `.js` specifiers and extensionless imports), signatures,
and aliased symbols. Only in-root bodies count. This is static analysis, not
a type-check gate: no external test or runtime packages are installed. Unresolved
or dynamic calls are not guessed by name. Passing a function as an argument
is not a call. A call belongs to the nearest named function or method;
anonymous callbacks inherit their caller, defaulting to `path:1#<module>`.

Tests are the sorted unique files reached by following callers backwards,
including the target itself and folding nested callers into their enclosing
functions for reachability only. Test paths include `test/`, `tests/`,
`__tests__/`, `test.ts`, `*_test.*`, `*.spec.*` and `*.test.*`. Remeda's
`*.test-d.ts` files participate as sources and callers, not `*.test.*` tests.
