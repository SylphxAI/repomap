# Locked Verified replication of mark localization

Passed D+ on a new panel. Freeze this test before dispatch. Not a blind
benchmark: public aggregates already reported. No tuning on this benchmark,
no reruns except infrastructure, no use of examples or failure cases, no
reselection based on these results. Publish negatives too.

Use the [previous replication](PROTOCOL.md) setup (same merged product,
manifest and dataset, shared hybrid search, 500 cases in 25 shards under
manual CI only; aggregate-only, no issue logs), replacing the read planner
with the **exact same** two highlight calls as [D+](../marks/PROTOCOL.md).
`measure.revise`, frozen at `97a4c62`, weights SHA-256
42b64cb3533922875963347e21fe5920e35d2c9d1dccad0034da72b85dc4f44c.
Use identity path IDs. One contained mark per raw slot at ten in each arm;
leave tail untouched. Keep full contexts. Measure marks alone: never give
credit for their union with context. No expected change to All@10 (all
targets at ten distinct files). Measure inclusive lines marked, and p50/p95
added time including reads for both arms. Not a token saving.

Transfer requires more exact-any in ten raw slots than both native coordinates
and lexical marks on 500 tasks AND on the nested 71 multi-file tasks. Report
W/T/L vs each, two-sided exact sign tests for overall exact-any (descriptive,
not independent due to repository clustering), overlap any/all and exact all
at ten, repeat metrics on multi. Require agreement with release scorer on
shared metrics; include insertion anchors per Verified, unlike D+. No claim
about complete fixes, generalization beyond these tests, or speed. No changes
to the product or new model selection from this test.

Environment correction: 51632633736 failed on synthetic smoke before data access (missing packaging import). Supply packaging 25.0 explicitly. No change to locked code or test.
