# Length-constrained read plans on development sets

[51571855002](https://github.com/SylphxAI/repomap/actions/runs/51571855002), manual bench.yml at `2d4acb6`. [Protocol](../../BUDGET.md); see refs.log and summary.json. Compare with [uncapped scope](../51567104721), same frozen model. Raw top ten, ordered path slots including duplicates unchanged, at most native line count **per query**. Eligible: at least one old interval. Multi: edits multiple files; exact all = all nonempty old intervals. Subject diagnostic shares fixes with reports. Reused DEV, not blind evidence.

Group | Eligible (multi) | Overlap any | Exact any | Multi exact any | Multi exact all | Lines
---|---:|---:|---:|---:|---:|---:
Reports DEV |70 (41)|34→36|4→7|4→6|0→0|116736→106735
Subjects diagnostic |70 (41)|44→45|3→7|2→4|0→0|134743→126063
Subjects DEV |439 (261)|211→221|16→46|10→30|1→2|335222→314318
Python DEV |182 (40)|78→81|6→11|2→4|0→0|130730→126281

Exact any wins/losses: 4/1 on reports, 5/1 diagnostic, 30/0 subjects and 5/0 Python. Overlap wins/losses respectively 3/1, 2/1, 17/7, 6/3. Positive on any-hit metrics across panels, but only two multi-file cases with all old ranges exactly recovered on subjects and none on reports. Not a file ranker. Offline span simulation, no statement about product latency, symbol semantics, displayed snippets, token counts, generalization or solves.
