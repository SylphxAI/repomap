# Native hybrid development replay — not for production

[51553380347](https://github.com/SylphxAI/repomap/actions/runs/51553380347), `cec54b6`. Manual `bench.yml` dispatch at this commit; see [NATIVE.md](../../NATIVE.md) and refs.log. Prior 51552914638 stopped at a harness assertion: inserting extra spans for existing files can truncate the last distinct paths. Evaluate the returned list, not the pre-render count. No substitution of failed cases.

All required files in top ten distinct paths; multi subset in parentheses. Both arms use the same returned slate. _files includes tests in lookup; _core excludes files the engine tags tests, also dropping those from gold and skipping empty gold. Issue panels target production files already. Subject diagnostic reuses the 82 report targets. OOF = grouped cross-validation, not fresh test.

|Group|_files|_core|
|---|---|---|
|History OOF|646→825/1441 (229→399/851)|818→840/1258 (193→203/483)|
|Report OOF|330→336/472 (65→65/151)|330→336/472 (65→65/151)|
|Subject DEV|222→277/514 (66→102/292)|281→277/444 (53→47/168)|
|Subject diagnostic|58→53/82 (22→21/43)|58→57/82 (22→23/43)|
|Report DEV|61→53/82 (25→20/43)|60→61/82 (24→25/43)|
|Python DEV|141→136/182 (20→20/40)|143→145/182 (22→23/40)|

12/13 extra history projects improved All@10 (one tied) on the inclusive view, but on its filtered view only 3 improved and 6 regressed. Different targets and denominators, not an isolated causal effect of test paths. Top-one on the report OOF fell 223→217 and on report DEV fell on both views. No transfer across all panels. Reject this replacement; parameters preserved only for audit. No measurements of production latency, span accuracy, benchmark or blind performance here.
