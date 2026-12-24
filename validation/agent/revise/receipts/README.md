# The agent improved on ambiguous tasks but did not meet the token goal

[Fixed before trials](https://github.com/SylphxAI/repomap/tree/16b8dd5/validation/agent/revise). 138 synthetic method changes across 55 Go packages, 414 episodes, 698 real offline Qwen2.5 Coder 7B llama.cpp calls. A solve requires every correct caller rename, no spurious edit and a package type check. All prompts, initial failures and retries charged. Constrained menu agent, not a coding benchmark solve.

|Arm|Ambiguous /87|Tokens|Simple /51|Tokens|Pooled /138|Tokens|
|---|---:|---:|---:|---:|---:|---:|
|rg|11|50,451|28|13,323|39|63,774|
|2.0 trace|15|43,021|28|13,245|43|56,266|
|impact (#226)|27|36,998|28|12,990|55|49,988|

**Primary:** 31 package clusters. Impact vs trace 15 wins / 69 ties / 3 losses, +13.79 percentage points [5.19, 22.50], 14.00% fewer tokens [7.04, 21.55]. Vs rg: 17 / 69 / 1, +18.39 pp [10.59, 26.74], 26.67% fewer tokens [20.57, 32.86]. Paired package bootstrap percentile intervals, 10,000 draws, descriptive, not accounting for common ancestry or correlated packages. Neither comparison meets the 30% savings target. All primary gains came from ambiguous tasks; across all tasks vs trace, +8.70 pp and −11.16% tokens.

**Mechanism:** Unlike the earlier always-ALL run, the model emitted both Y and N in 81/148 primary impact calls. First-turn exact solves were 8 / 11 / 25 for rg / trace / impact. Full recall in the first menu (including fallback) 87 / 55 / 77; automatic acceptance of the full menu would have solved 0 / 11 / **44** without the model. The first menu thus mattered more than the model, which frequently rejected correct edits. Result supports this restricted tool workflow, not an advantage over a language-aware renamer, not general agent ability, not attributable to #225. No inference on new projects.

From the parent directory, `python3 -B audit.py | cmp - receipts/results.json` checks the schedule, pinned panel, decisions, checks recorded, token arithmetic, paired results and bootstrap. Also ran `python3 -B audit.py --check /absolute/old /absolute/new` to reconstruct the panel from the pinned Go toolchain, verify prompts, replay retrieval and recheck all attempted edits. No source, private logs, model or raw conversations in the export.
