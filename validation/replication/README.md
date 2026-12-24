# Verified replication: exact gains did not transfer

The frozen planner's primary improvement on [D+](../reads) **failed to
replicate** on SWE-bench Verified. No release or retuning. File results are
unchanged by design. Overlap improved, but that does not imply exact ranges,
let alone resolution. The point estimate on exact is worse; the descriptive
two-sided sign test on the 17 discordant pairs gives p=0.332, not compelling
evidence in either direction. Issues cluster within repositories. The suites
also differ in languages, scale, query source and insertion convention.

|Metric at ten|Native|Planner|Wins / ties / losses|
|---|---:|---:|---:|
|Exact any (primary)|28/500|23/500|6 / 483 / 11|
|Exact all|14/500|13/500|3 / 493 / 4|
|Overlap any|279/500|285/500|17 / 472 / 11|
|Overlap all|183/500|190/500|17 / 473 / 10|
|All files|437/500|437/500|0 / 500 / 0|
|Multi exact any|2/71|2/71|1 / 69 / 1|
|Multi exact all|0/71|0/71|0 / 71 / 0|
|Multi overlap any|44/71|45/71|2 / 68 / 1|
|Multi overlap all|4/71|4/71|0 / 71 / 0|
|Multi all files|40/71|40/71|0 / 71 / 0|

Raw line charge 480,844 → 470,362 (−2.18%). Additional caller p50 80.39 ms,
p95 161.01 ms including file reads. This is not a token or speed win. All files
uses distinct paths; interval metrics consume raw slots including duplicates.

[Protocol](PROTOCOL.md) · [CI](https://github.com/SylphxAI/repomap/actions/runs/51575431278) · [Unmodified aggregate including toolchain and hashes](results/51575431278/aggregate.json)

Reproduction: follow the exact [manual CI workflow](https://github.com/SylphxAI/repomap/blob/5ade588662c0586c614953b94c28e10b580cf9db/.github/workflows/bench.yml)
in CI only, not for development. It pins the harness via the dispatched SHA
`5ade588662c0586c614953b94c28e10b580cf9db`, product `bf30095`, dataset via
manifest and both models via digests. Build once, run all 25 disjoint shards
with `check.py run`, merge only when all pass. Requires the public dataset,
source pins and Potion assets. Preserve the branch guard and set `GITHUB_SHA`
to the dispatched source. No need to rerun for checking arithmetic: `check.py`
exports `sign_test` for the published wins and losses. No issue data here.
