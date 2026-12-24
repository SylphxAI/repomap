# Git origin intervals don't support precise enough reads

[Open DEV run](https://github.com/SylphxAI/repomap/actions/runs/51608968759) at `b4c0de1`, manual bench.yml. [Prospective protocol](../../LINEAGE.md). Insertion-only omitted. Multi by changed paths. Columns marked + are **optimistic extra exact-any** assuming no displacement and perfect choice among the first n origin blocks per raw slot.

|Panel|Eligible|Overlap any|Exact any|Multi exact any|Multi exact all old|+1|+5|+unlimited|
|---|---:|---:|---:|---:|---:|---:|---:|---:|
|Reports|70|34→13|4→6|4→6|0→0|2|3|7|
|Python|182|78→28|6→9|2→5|0→0|3|13|19|
|Subjects|439|211→124|16→25|10→17|1→2|9|23|36|

Reject before fitting. Even the top-five ceiling misses five points on reports (3/70), with large actual overlap losses on every panel. Only 1/105, 4/191 and 6/1,417 multiline labels respectively in the unlimited pools. Not benchmark or blind results.
