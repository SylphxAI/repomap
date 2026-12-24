# Synthetic first-parameter migration

Agent-facing contract: **Use tracing with three attempts.** Show the target method,
`type <OptionType> struct { Trace bool; Attempts int }`, and a menu of client calls.
Ask for a single keyed Go literal and all and only the calls to the target method.
The grader supplies the type declaration and prepends the new parameter and
argument, keeping the old arguments (and any explicit receiver) in place. The
method body is unchanged; this tests call-site configuration, not runtime behavior.

## Offline harness

Run in the harness directory on Go 1.27.4 linux/amd64 with `pins.json` and the
pre-fetched `../.local/sign-fetch/gopath/pkg/mod` cache. Use an empty, private,
absolute output directory. No fetch step is performed.

```sh
export CGO_ENABLED=0 GOPROXY=off GOTOOLCHAIN=local GOENV=off GOWORK=off GOFLAGS=
go test corpus.go corpus_test.go
go run corpus.go /absolute/empty/work
```

The harness verifies extracted module h1 sums. Only matching root Go files are
included. Nonstandard production imports exclude a root; external tests and
same-package tests importing nonstandard packages are omitted. Only toolchain
`std` export files from GOROOT's `go list` are available to `go/types`. Module
sources and submitted expressions are never built, generated, tested or run.
Work copies are original sources; patches are in memory.

## JSONL protocol

- Read tasks through `null`: `Package, Target, Name, OptionType, Def, Sites, Hits`.
  Sites (also `Def`) have `Key, Caller, File, Line, Offset` (one-based line,
  zero-based byte offset of the original identifier). **Keep Hits private**;
  there is no `Want`. `OptionType` concatenates ASCII receiver base and method
  (first letters uppercased), then `Options`. Exclude existing identifier
  collisions, ambiguous generated names/target keys and shadowed built-ins.
- Send one job per line: `Package, Target, Argument` (strings), `Edits` (distinct
  zero-based indices into `Sites`; order irrelevant). Map any menu labels to the
  original indices first. Read one `Check` per job: `Pass, File, Line, Msg`.
- Example argument for `(*store[T]).Put`: `StorePutOptions{Attempts:3,Trace:true}`.
  The grader checks a single-line expression (≤512 bytes; ASCII word characters,
  spaces, tabs, braces, comma and colon only), parsed as exactly one typed struct
  literal with both keyed fields in either order. Only predeclared `true` and a
  Go integer literal of value three qualify. No expressions with calls, comments,
  operators or extra statements. Suggested generation grammar (leaves the type,
  keys and values to the agent; append the menu selection separately):

```text
literal ::= ident ws "{" ws field ws "," ws field ws "}"
field   ::= ident ws ":" ws (ident | [0-9]+)
ident   ::= [A-Za-z_] [A-Za-z_0-9]*
ws      ::= [ \t]*
```

Require the initial package to type-check. Keep non-test methods with bodies,
only direct selector calls, ≥1 cross-file hit, ≤8 resolved hits and ≤24 same-name
selector calls (including unrelated receivers). Both simple and ambiguous tasks
remain eligible. The reference patch must type-check; changing the declaration
alone must fail an independent compiler check. Passing jobs need the requested
literal, exact client set **and** fresh whole-package type check. Package-local
only; no claims about reflection or downstream clients.
