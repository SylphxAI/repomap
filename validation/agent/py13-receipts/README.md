# CPython 3.13 historical statement replay

[Protocol](../PY13.md), frozen in fe236f4. Same CPU and Qwen 7B serving setup as [seven](../SEVEN.md), Ubuntu worker, `PYTHONHASHSEED=0`, one physical query call and two repair calls for each of 16 requests. A first launch failed readiness (connection refused **before any calls**); the completed evaluation used 48 physical model calls. No failed completions or retries within the trial. Redact with `sed 's/!= 80:/!= 112:/' redact_history.py | python3 -B - .local/py13 py13-receipts`.

Arm | Prompt | Generated | Charged total | Site visible | Wrong location | Wrong statement | Match
---|---:|---:|---:|---:|---:|---:|---:
Old + symbols |25934|730|26664|5|14|1|1
Merged + windows |13824|695|14519|6|13|1|2

Total physical usage 40,073 including 1,237 generated. **45.55% fewer charged tokens**, one extra match, 1 win / 0 losses / 15 ties. Most target sites absent for both workflows. A caller-side comparison, not native ranking effect. **Not a solve-rate result**: match only means reproducing a historical AST statement on a hand-selected small change. No end-to-end software tests, no evidence of generalization or statistically reliable improvement.
