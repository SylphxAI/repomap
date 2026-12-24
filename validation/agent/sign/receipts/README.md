# Synthetic argument + call migration: 488 local agent episodes

[Protocol](../README.md) at `baad3d7`. **Missed** the joint target: sites saved 22.64%, not ≥30%, against 2.0 on the primary stratum. The gain vs rg does not compensate for that miss. Replayed all menus with matching binary hashes, prompts, requests and compiler checks. One local model call per episode, no retrieval errors. Solved = exact call set + correct keyed literal + fresh type check. Not a behavioral fix.

|Arm|Ambiguous /87|Tokens|Simple /35|Tokens|Pooled /122|Tokens|
|---|---:|---:|---:|---:|---:|---:|
|rg|0|30,176|6|7,424|6|37,600|
|2.0 trace|4|23,054|5|7,319|9|30,373|
|impact caller|18|18,097|5|7,032|23|25,129|
|impact sites|24|17,834|5|7,047|29|24,881|

**Ambiguous tasks**, sites vs trace: 21 wins, 65 ties, 1 loss, +22.99 pp [11.49, 35.37], savings 22.64% [11.83, 32.94]; vs rg: 24/63/0, +27.59 pp [15.12, 41.03], 40.90% [34.41, 46.39]; vs caller 6/81/0, +6.90 pp [1.12, 15.15], 1.45% [−0.76, 4.35]. Descriptive 95% module bootstrap (24 clusters), not adjusted for related studies. No convincing token advantage over caller-level filtering. No simple-task improvement.

|Ambiguous only|Fallback to rg|All sites visible|Exact menu¹|Invalid|Used ALL|Exact selections²|
|---|---:|---:|---:|---:|---:|---:|
|rg|0|87|0|12|73|0|
|2.0 trace|37|53|8|18|66|6|
|impact caller|3|73|62|21|64|43|
|impact sites|3|73|70|24|61|48|

¹ Automatic batch with a correct argument. ² Agent chose correct sites, ignoring argument correctness. Many menus are better than the agent; constrained generation can still fail, including hitting the length cap. The same-name distractors, local package boundary and eligibility filters heavily influence the comparison. No claim vs a semantic codemod or about historical repair, no attribution to #225. See [results](results.json) for all strata.

`python3 -B score.py | cmp - receipts/results.json` from the parent directory. With sources fetched per protocol and both binaries: `python3 -B score.py --check /absolute/old /absolute/new | cmp - receipts/results.json`. No repeat inference required. Fresh inference can vary across hardware.
