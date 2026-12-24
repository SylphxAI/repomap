# Returning site lines helped menu precision; not a joint win

[Protocol](../SITES.md), frozen at 2268c8d before the new arm on the **same development tasks** as [revise](../receipts). 138 additional episodes, 219 additional offline 7B calls, every episode included. Exact, compiler-checked synthetic caller migration, not general code repair.

|Arm|Ambiguous /87|Tokens|Simple /51|Tokens|Pooled /138|Tokens|
|---|---:|---:|---:|---:|---:|---:|
|rg|11|50,451|28|13,323|39|63,774|
|2.0 trace|15|43,021|28|13,245|43|56,266|
|impact caller|27|36,998|28|12,990|55|49,988|
|impact sites|30|35,639|29|12,699|59|48,338|

**Primary:** sites vs trace 18 wins / 66 ties / 3 losses, +17.24 pp [6.85, 27.27], 17.16% fewer inference tokens [9.07, 25.25]. Vs rg: 20/66/1, +21.84 pp [12.33, 31.52], 29.36% fewer tokens [23.20, 35.40]. Vs caller: 6/78/3, +3.45 pp [−3.49, 11.11], 3.67% fewer tokens [−1.74, 8.84]. Descriptive 95% paired package bootstrap (31 packages). Neither comparison cleared 30%. No conclusive gain in agent outcomes over caller-level impact.

**Mechanism:** on ambiguous tasks the menu itself would have solved 69 with sites vs 44 with callers by automatic acceptance. Full recall including fallback fell 77→76; tools had zero errors. The model still rejects many correct edits, returning mixed Y and N in 81/146 calls with sites. It solved 28 on the first attempt and 2 more with type-error feedback. All attempts counted. The line filter does not provide compiler-exact renaming and can drop valid sites. Audited prompts and type checks, reran retrieval for the new arm, and reproduced the JSON from redacted receipts per protocol.
