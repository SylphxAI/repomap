# Read budgets on hybrid development queries

[51560910043](https://github.com/SylphxAI/repomap/actions/runs/51560910043) manual bench.yml at `23e04e9`. [Method](../../LENS.md). Production → simulated allocation; first ten raw slots only. Complete paths and number of distinct paths (sum) include insertion-only; all other columns exclude insertion-only queries. Multi denotes multiple edited files, not necessarily multiple files with old lines. Exact all requires every nonempty old range; exact any needs just one.

Group | Eligible (multi) | Complete paths | Overlap any | Exact any | Multi exact any | Multi exact all | Paths | Lines
---|---:|---:|---:|---:|---:|---:|---:|---:
History OOF |1247 (763)|624→548|533→517|43→139|28→83|4→11|13268→8357|1095989→742381
Reports OOF |472 (151)|327→287|213→206|28→64|13→28|0→2|4457→2704|344467→226281
Reports DEV |70 (41)|58→43|34→37|4→12|4→10|0→0|776→457|116736→75423
Subjects diagnostic |70 (41)|55→43|44→43|3→14|2→10|0→0|740→460|134743→102392
Subjects DEV |439 (261)|212→171|211→204|16→59|10→38|1→3|4621→2844|335222→238347
Python DEV |182 (40)|139→126|78→79|6→17|2→5|0→1|1694→990|130730→84807

Consistent gains in at least one exact hit and fewer lines, but substantial diversity loss, mixed overlap and still near-zero complete multi-hunk localization. Reject as a retrieval replacement. No held-out or production results.

**Audit correction.** `lens.features` in the frozen revision upcast the quantized columns to float64 when stacking the neighborhood maxima. The writer serialized eight bytes per element; the reader fit 328 byte columns instead of 41 quantized ones. The counts above describe that implementation, NOT a valid test of the intended feature model. Do not reuse its coefficients. The later path-constrained study corrects the conversion and asserts the end-to-end feature dimensions and values.
