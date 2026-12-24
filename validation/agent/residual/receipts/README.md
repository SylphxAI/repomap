# Package replication: higher solve rate, missed token target

[Prospective design](../README.md) at `5b643cbf0d5ea479fba4f70e9ec060aa71f78dd5`. Four interleaved arms on the same 133 synthetic Go caller migrations. 532/532 episodes, 909 local Qwen2.5 Coder 7B calls including failures and retries. All controls, menu retrievals, prompt and request digests and compiler checks replayed; both binary digests matched. Redacted event audit reproduces `results.json` byte-for-byte. No invalid choices or tool errors.

|Arm|Ambiguous /78|Tokens|Simple /55|Tokens|Pooled /133|Tokens|
|---|---:|---:|---:|---:|---:|---:|
|rg|9|43,389|24|17,085|33|60,474|
|2.0 trace|13|39,007|24|16,564|37|55,571|
|impact caller|23|33,113|24|16,940|47|50,053|
|impact sites|23|32,555|24|16,940|47|49,495|

**Ambiguous tasks:** sites vs trace 12 wins / 64 ties / 2 losses, +12.82 pp [5.06, 20.78], 16.54% fewer inference tokens [8.53, 24.75]; vs rg 15/62/1, +17.95 pp [9.09, 27.06], 24.97% fewer tokens [16.42, 33.33]. Neither cleared 30%. Vs caller 1/76/1, 0 pp [−3.95, 3.85], 1.69% fewer tokens [−1.08, 5.06]. Descriptive 95% package bootstrap, 29 packages, not independent codebases.

Sites improved exact automatic menu acceptance over caller (57 vs 51), but full recall including fallback fell from 72 to 71. Each arm solved 21 on the first attempt and two more with feedback. Both agents substantially underperformed their deterministic controls. The solve and token gains over old trace are consistent with the earlier [caller study](../../revise/receipts); **no added solve gain here from the new line projection**. No evidence of general issue repair or improved SWE-bench performance.
