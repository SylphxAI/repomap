# Preferences between faulty and repaired code did not improve file retrieval

[Open DEV run](https://github.com/SylphxAI/repomap/actions/runs/51600519218) at b6cdc8b, replay workflow_dispatch bench.yml. [Fixed protocol](../../DIRECTION.md). Training: 8,181 history and 1,386 report old/new pairs. Each treatment shown fused with native search; tests indexed. Exact lexical means window token overlap, not line localization.

|Panel|Native All@10|Lexical|Ablated|Direction|Direction wins/losses vs native|Multi native → direction|
|---|---:|---:|---:|---:|---:|---:|
|Reports (82)|61|57|56|57|3/7|25→22|
|Python (182)|141|134|135|138|4/7|20→21|
|Subjects (514)|222|248|246|247|37/12|66→82|

Reject. Direction beats the ablation by one to three complete hits but not lexical across panels, and loses vs native on both report panels. Only one subject rescue outside the native returned slate. No blind evaluation.
