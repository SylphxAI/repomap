# Read sites within native paths

[51567104721](https://github.com/SylphxAI/repomap/actions/runs/51567104721), manual bench.yml at `b741742`. [Protocol](../../SCOPE.md); 41-column representation, widths and values checked by automated roundtrip. Paired first ten raw slots; paths including duplicates unchanged. Eligibility: at least one nonempty old range. Multi: multiple edited files. Exact all: every nonempty old range. OOF holds out projects, diagnostic reuses the reports' fixes.

Group | Eligible (multi) | Overlap any | Exact any | Multi exact any | Multi exact all | Lines
---|---:|---:|---:|---:|---:|---:
History OOF |1247 (763)|533→607|43→68|28→42|4→4|1095989→1404418
Reports OOF |472 (151)|213→234|28→34|13→15|0→1|344467→391670
Reports DEV |70 (41)|34→39|4→5|4→5|0→0|116736→185332
Subjects diagnostic |70 (41)|44→54|3→7|2→4|0→0|134743→211017
Subjects DEV |439 (261)|211→235|16→37|10→24|1→2|335222→429471
Python DEV |182 (40)|78→85|6→9|2→3|0→0|130730→159482

Both measures of *any* hit improve on all panels, but this comes with more lines on every panel, up to 59% more. On reports DEV only 3 exact wins and 2 losses; no complete multi-file exact hits on either DEV report panel. Do not ship. No latency or product claims.
