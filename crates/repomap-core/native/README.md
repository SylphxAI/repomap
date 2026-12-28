# Graph kernels

`src/graph/kernels.sx` owns call eligibility, the declaration, file and
import invalidation rules, rank reuse eligibility and PageRank scalar math.
`src/graph/resolve.sx` orders call targets by receiver, owner and scope
and rejects ambiguous sets. `src/index/selection.sx` recognizes fixture
subtrees and decides when to defer them. `src/query/ranking.sx` assigns
binary32 search weights, priors and penalties. `src/query/match.sx` classifies constructor deltas. The five modules are
concatenated in lock order, without preprocessing.
Rust owns collections, edge traversal and ordered floating-point sums and
divisions. Positive normal damping uses an exact integer product. Inputs
below twice the minimum normal or outside the positive finite domain
keep the host IEEE behavior. The release probe compares every mantissa
at both limits of the integer path with hardware multiplication.

GNU/Linux x86-64 links the Silex archive via its generated shim. Both are
outputs for this module only, not a bundled compiler. Other targets use
the same unsigned function bodies directly; the calling convention is
not portable. `graph.lock` detects drift, not proof validity.

Run from `crates/repomap-core` with Silex revision
`956b0a33b1e29f0b8c0017cbcc7b1e644fd7d9c1`:

```sh
SILEXC=$(command -v silexc) cargo test --release --locked --lib graph::delta -- --nocapture
```

This rebuilds on fresh targets and changes to inputs or compiler, requires
all 196 obligations and 23 non-structural translations and checks both
outputs byte for byte before linking the fresh archive. Public builds need
no access to the private toolchain. To change a kernel, use `rust2silex`
for new scalar signatures and bodies, retain the shared `u64` subset and
review contracts, ABI preconditions and coverage counts. Regenerate with:

```sh
out=$(mktemp -d)
sources="src/graph/kernels.sx src/graph/resolve.sx src/index/selection.sx src/query/ranking.sx src/query/match.sx"
cat $sources > "$out/graph.sx"
silexc build "$out/graph.sx" --target x86_64-linux --emit staticlib \
  --prove --tv -o "$out/librepomap_graph.a"
cp "$out/librepomap_graph.a" "$out/librepomap_graph.rs" native/
sha256sum $sources native/librepomap_graph.{a,rs} >graph.lock
```
