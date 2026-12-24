# Shorter declaration prompts didn't improve solves reliably

[Panel](PANEL.md) and [trial](TRIAL.md) at `63a7086`, collection code at `9d94a2c`, analysis locked at `2945f7a` before scoring. 192/192 offline one-turn 7B calls. Each task had a real type error on a positive example plus a clean pre-change test and a working maintainer fix. Replayed all retrievals, menus and prompts before judging against both tests and the maintainer syntax. See [episodes](episodes.json) for redacted commitments and [results](results.json) for the recomputable summary (`python3 -B receipts.py | diff - results.json`). No empty menus, retrieval errors or length stops. No dropped tasks.

| Workflow | Valid edits | Clean | Solved /48 | Prompt + generated tokens |
|---|---:|---:|---:|---:|
|Lexical|34|12|3|25,887 + 696|
|2.0 context + lexical|34|15|6|27,240 + 705|
|Compact lexical|32|13|4|16,063 + 702|
|Focus (search + compact)|40|14|4|16,047 + 793|

**Failed** the joint bar. Focus cut aggregate inference tokens by 39.74% vs context but lost two net solves (2 wins : 4 losses, paired package-bootstrap 95% interval −12.77 to +3.85 pp). Vs lexical, saved 36.65% and gained one net solve (3:2, −4.65 to +8.70 pp). Vs compact, saved nothing and tied (1:1, −6.12 to +5.17 pp). The savings are consistent with just shrinking the menu. A compiler pass alone would overstate success in every arm. This one-repository, constrained generation trial is not a product effect estimate or evidence for general issue resolution.
