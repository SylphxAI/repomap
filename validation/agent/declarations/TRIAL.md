# Locked agent protocol

After synthetic smoke only. No look at individual case contents or inference. All of PANEL.md, 48 tasks × 4 workflows, Qwen2.5-Coder-7B-Instruct Q4_K_M via `../serve7.sh`, greedy, paired seeds, shuffled arms per task. One local model turn choosing an editable row and action with grammar-constrained prefix, then generating free TypeScript on that line (105 token stop budget including the prefix). No retries. Truncated and invalid edits count against the method; empty menus get no credit. Judge only after collection. A real constrained one-step agent, not a general coding-agent or SWE-bench solve trial. New positive examples supply user intent; not a blind issue-only setup.

All get the same diagnostic and ≤400-unit example excerpt, same prompt scaffold and same search terms. Only the `.d.ts` files of the **parent** package as source tree. No git, package config or compiler feedback about edits. `REPOMAP_EMBED=0`. Deterministic client uses:

- lexical: exact identifier inverted scoring (compiler words upweighted, rare terms favored), ±2 lines.
- context: RepoMap 2.0.0 `context --query ... --tokens 800`, read returned anchors even when body omitted, lexical windows after.
- compact: lexical ±1, same smaller budget as focus. Essential control to separate shortening from search.
- focus: merged #225 `search --limit 24`, first line of hit, top three identifier matches within hit, ±1 windows, then compact. **Application-level** projection; not a new product feature or isolating the effect of #225.

40 lines/3200 trimmed bytes for standard, 11/900 small. One source line ≤400 bytes, skip blank and common comment prefixes. Same source order, reduce menu from end if necessary for 3.5k byte overall safety cap. No matched code means fallback to first eligible line. All usage from server (prompt + completion, no external API); raw CLI output isn't submitted. No latency or throughput inference here. No project execution; in-memory TypeScript typecheck only.

Primary joint bar for focus vs **both** lexical and context: ≥30% fewer total inference tokens and more solved, paired package bootstrap lower 95% limit for solve difference above zero in each (20k draws with replacement of the 35 packages, case-weighted, seed 3840; pointwise, exploratory). Report compact with the same accounting; without a solve advantage over compact, no evidence that search itself helps. Publish redacted receipts with private SHA commitments plus replay checks, including invalid outcomes. No generalization to other packages, languages, models or longer edits from one public repository.

Follow PANEL.md, build `cargo build --release --locked -p sylphx-repomap` at `f1ae924b00324149ce53b9a07256b5a65618d17b` (2.0.0) and `bf30095195bae336dd903906f4d25e7a92a44010` respectively (OLD, NEW absolute binary paths). With `../serve7.sh` running:

```
python3 -B smoke.py "$OLD" "$NEW"
python3 -B experiment.py "$D" "$OLD" "$NEW"
```

Analysis locked while inference in progress, before scoring or examining outputs. `python3 -B receipts.py "$D" "$OLD" "$NEW"` replays each retrieval, menu and prompt using the collection binaries, then checks the recorded model action. Run in a clean directory without `episodes.json` when generating new receipts. With the published file, `python3 -B receipts.py` reproduces the aggregates directly. The percentile interval uses ranks 500 and 19,500 (one-based; two-sided 95%), counting every case in a redrawn package once per draw of that package. Savings = 1 − (sum of all focus usage)/(sum of all comparator usage). No winsorization, retries or dropped cases. Private record hashes cover LF-terminated serialized episodes including model response metadata; reproduction on another runtime need not be bit identical.
