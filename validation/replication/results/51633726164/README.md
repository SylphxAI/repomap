# Locked Verified replication: partial transfer, gate missed

[Plan](../../MARKS.md) · [run](https://github.com/SylphxAI/repomap/actions/runs/51633726164) · [aggregate including all W/T/L pairs and provenance](aggregate.json). 25/25 shards, 500 paired cases; no changes to retrieval. One range per raw slot at ten. Native = whole returned range. Lexical and Mosaic = **marks within** those ranges. The full reads are still required.

|Measure|Native|Lexical|Mosaic|W/T/L vs native|W/T/L vs lexical|
|---|---:|---:|---:|---:|---:|
|Exact any /500|28|45|51|24/475/1|17/472/11|
|Exact all /500|14|19|22|9/490/1|6/491/3|
|Overlap any /500|279|95|112|0/333/167|31/455/14|
|Overlap all /500|183|35|43|0/360/140|14/480/6|
|Multi exact any /71|2|6|6|4/67/0|2/67/2|
|Multi exact all /71|0|0|0|0/71/0|0/71/0|
|Multi overlap any /71|44|18|21|0/48/23|3/68/0|
|Multi overlap all /71|4|0|0|0/67/4|0/71/0|

Exact-any two-sided sign p = 0.00000155 vs native and 0.345 vs lexical, descriptive only. The learned marks beat native ranges for exact hits but only **tie** lexical on multi-file exact-any. No evidence of complete multi-file exact coverage. This fails the locked transfer rule despite the positive [D+ trial](../../../marks). The native coordinates retain far more overlap. Keep the contexts. Inclusive lines 480,844 native, 5,000 lexical, 5,734 Mosaic; **not** fewer tokens or lines read. Median 204.58 ms and p95 583.32 ms extra for planning both clients including reads, not graph update latency. All@10 remains 437/500 (40/71 multi) by construction. Research only; no shipping recommendation or retuning from this result.
