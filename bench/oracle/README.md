# Checking `impact --oracle`

This mode reads local source once and answers queries about that version. It
builds a separate in-memory graph only on request, without loading or changing
the ordinary snapshot. A compiler is needed to **generate reference answers**,
not to run RepoMap. See [CLI usage](../../docs/reference/cli.md).

## What the answers mean

- `callers` lists direct callers by declaration, not references or individual
  call sites. Bindings, receiver types and arity can distinguish candidates.
  The resolver can also use a unique name within a language family; that
  heuristic can be wrong. Some ambiguous calls have no edge.
- `implementors` lists concrete definitions from explicit heritage, Rust trait
  implementations and Go package method sets where supported. This is not a
  whole-program type checker. No claim of complete implicit conformance,
  overload resolution, generic substitution or runtime dispatch.
- `tests` is the smallest set of test files containing the target or reached
  by following callers and enclosing functions. Cycles count once. File names
  and paths determine test status. This does not infer a test runner's build
  targets, fixtures, inline tests or execution coverage. Implementation links
  are separate from call edges. Run a broader suite for uncertain changes.

Syntax cases exercise Rust, TypeScript (including TSX syntax), JavaScript,
Python, Go, C, C++, Java, C#, Ruby, PHP, Kotlin, Swift, Lua, Zig, R, GDScript,
Gleam and Elm. SQL and Kubernetes YAML use dependency edges instead of
function calls: for example, a view reading a table or a workload naming a
ConfigMap. These cover selected static SQL forms and manifest fields, not
arbitrary SQL dialects, templates, cluster state or namespace resolution.
Not every relation exists in every language. Run `cargo test --locked
--workspace` for the labelled cases, including negatives.

Use a stable tree. The walk skips hidden and ignored files, symbolic links,
`target`, `build`, `node_modules`, `dist`, `vendor`, files over 4 MiB and
non-UTF-8 content. Only supported sources count. A scan is not an atomic
filesystem snapshot. No project build flags or conditional compilation.

## Reproduce the measurements

Run from the checkout root. The [receipts](receipts/) use Linux x86-64,
AMD EPYC 9454P, a 16 CPU quota and 24 GiB memory limit, Rust 1.100.1, the
locked release build and Python 3.11. Timings depend on the machine and load.

```sh
cargo build --release --locked -p sylphx-repomap
bin=${CARGO_TARGET_DIR:-target}/release/repomap
python3 bench/oracle/scale.py generate /tmp/scale-3841
python3 bench/oracle/scale.py run /tmp/scale-3841 "$bin" > /tmp/scale.json
```

The synthetic checkout contains **500,000 physical files**: 500 groups of
998 linked TypeScript files and two Go files each. Names repeat across
groups. The harness verifies the corpus, every returned field and the number
of answers. It sends one request at a time over pipes, from write and flush
through newline read, excluding JSON checking. Use `--raw` for all samples.
The first answer took **5.995 s** including startup and indexing. For 10,000
other distinct requests, median was **0.045 ms**, p95 **0.093 ms**, p99
**0.131 ms**, maximum **4.081 ms**. All 10,001 answers matched. This measures
warm query latency on that graph, not a cold CLI invocation or a bound for
arbitrary fan-out: traversal and output cost grow with the reached subgraph.

### Independent reference answers

First follow [TypeScript setup](ts/README.md) to fetch both pinned archives
and generate truth with TypeScript 5.9.3. Then use Go 1.27.4 on linux/amd64
as described in [Go setup](go/README.md):

```sh
printf '/tmp/ts-date-fns/src\t/tmp/ts-date-fns.json\n/tmp/ts-remeda/packages/remeda/src\t/tmp/ts-remeda.json\n' > /tmp/pairs
go run bench/oracle/go/main.go >> /tmp/pairs
python3 bench/oracle/score.py "$bin" /tmp/pairs > /tmp/score.json 2> /tmp/differences.jsonl
```

All 2,972 targets resolved across date-fns, Remeda and 19 Go standard library
packages. The scorer compares exact `(target, result)` pairs. Missing targets
still incur misses. Test truth follows the compiler's direct call graph, not
instrumented execution. Micro totals, not averages of per-project percentages:

| Relation | TP | FP | FN | Precision | Recall |
| --- | ---: | ---: | ---: | ---: | ---: |
| Direct callers | 5513 | 2 | 47 | 99.96% | 99.15% |
| Cross-file callers (subset) | 3529 | 1 | 30 | 99.97% | 99.16% |
| Implementors (Go only) | 320 | 0 | 0 | 100% | 100% |
| Reached test files | 4311 | 0 | 12 | 100% | 99.72% |

159 implementor pairs come from an empty interface. See [all differences](receipts/differences.jsonl)
for `[project, target, relation, false positives, false negatives]` and
[per-project results](receipts/score.json) for truth hashes and counts.
These scores apply only to the scoped compiler queries above, not all
languages or all possible projects. The language fixtures and scale corpus
are not included in the accuracy scores.

### Ordinary startup and shared memory

See [measurement definitions and baseline build](baseline.md). We compared
`f1ae924` with `7046548` (the release binary above). The second run fixed CPU
affinity and moved the temporary workspace to memory to limit I/O variation.

```sh
python3 -B bench/oracle/baseline.py /tmp/repomap-base "$bin" --pairs 10 --files 2048 > /tmp/paired-disk.json
TMPDIR=/dev/shm taskset -c 10-13 python3 -B bench/oracle/baseline.py /tmp/repomap-base "$bin" --pairs 16 --files 2048 > /tmp/paired-tmpfs.json
```

Median changes within pairs (negative means lower). Both files include all
samples. Neither run flushed the OS page cache.

| Run | Cold first map | Publish | Mounted first map | Four workers' PSS | Snapshot bytes |
| --- | ---: | ---: | ---: | ---: | ---: |
| [Disk](receipts/paired-disk.json) | +1.31% | +1.65% | −39.96% | −52.13% | unchanged |
| [Pinned, tmpfs](receipts/paired-tmpfs.json) | −0.48% | −8.75% | −50.90% | −52.79% | unchanged |

Only the controlled run passed all five no-increase checks. Cold startup
results are mixed, not evidence of a guaranteed speedup. The snapshot stayed
at 21,933,714 bytes. These measurements cover the existing map path, not
the private graph built by `impact --oracle`.
