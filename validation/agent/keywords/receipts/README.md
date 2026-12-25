# Batched Python migrations: more ambiguous targets solved with fewer tokens

[Protocol](../README.md) frozen at 83c91dc. Paired, randomized retrieval order for 418 new function targets in CPython; 1,254 episodes and 1,502 real local Qwen2.5 Coder Instruct 7B responses. No study of natural issue repair or of a new ranker. Tests the existing `impact --changed` (#228), **not** `impact --oracle --sites` or the speed work in #225. Not a fixed-client replication of the earlier [per-call experiment](../../binding/receipts), which found no gain over 2.0.

## Exact solves / total model tokens

|Population|2.0|#228|rg|
|---|---:|---:|---:|
|Ambiguous (88), primary|12 / 31,575|21 / 21,824|5 / 53,341|
|Multi-file (9)|0 / 4,080|0 / 2,977|0 / 11,374|
|Single-file (79)|12 / 27,495|21 / 18,847|5 / 41,967|
|Simple (330)|52 / 61,796|51 / 61,673|50 / 61,837|
|Pooled (418)|64 / 93,371|72 / 83,497|55 / 115,178|

**Passed the predeclared point-estimate bar on ambiguous targets only.** Versus 2.0: 10 wins, 1 loss, 77 ties, +10.23 percentage points [0.00, 22.64], 30.88% fewer tokens [16.84, 43.23]. Versus rg: 17 wins, 1 loss, 70 ties, +18.18 points [6.41, 30.77], 59.09% fewer tokens [49.18, 66.83]. Brackets: paired bootstrap percentile intervals, 10,000 resamples of 57 defining modules, not independent projects. The 2.0 solve interval includes zero, and both 2.0 interval lower bounds miss the joint bar. No multi-file solves; on simple targets the new tool lost one solve vs 2.0. Pooled savings vs 2.0 fell to 10.58%.

## Cost and coverage

|Primary arm|Covered tasks|Edit-all with correct names|Required calls visible / 220|Offered|Invalid tasks|Model calls|Prompt + generated|
|---|---:|---:|---:|---:|---:|---:|---:|
|2.0|88|15|220|749|33|139|30,620 + 955|
|#228|84|46|216|452|31|112|21,133 + 691|
|rg|88|0|220|1,362|48|213|51,711 + 1,630|

New diagnostics supplied 77 primary menus, file results 10. Each impact arm fell back to literal on one error (included); no empty fallbacks. Broader retrieval retained coverage but exposed more decoys. Fewer model tokens do not imply less end-to-end time: lookup, static projection, binding and compilation are not model tokens. The deterministic oracle knows the binding convention, and a specialized tool could solve these tasks without inference. This benchmark measures the specified client, not the need for an LLM.

## Audit

Rebuilt the menus from both binary digests, matched every request and replayed the recorded actions through the binding and compilation judge (`python3 -B -W ignore score.py --export /absolute/old /absolute/new` with the original private run). To check the [redacted events](events.jsonl), action criteria, charges and [summary](results.json) without the compiler inputs or model: `python3 -B -W ignore score.py | cmp - receipts/results.json` from `keywords/`. [Digests](meta.json) bind the inputs and original and exported streams. This does not resample responses. See the protocol to rerun inference; outputs may vary.
