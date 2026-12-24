# Seven-billion parameter local trial

See [SEVEN.md](../SEVEN.md) and the frozen runner at 096a9b1. Offline llama.cpp, Qwen2.5-Coder-7B Q4_K_M. One early preflight exited before generation (server not yet ready); no sampled query or repair was repeated. All 32 calls in the completed run accounted for 40,333 prompt and 825 generated tokens. Queries charged to each arm below, not tripled in that physical count.

|Arm|Visible faulty lines /8|Solved /8|Prompt|Generated|Total|
|---|---:|---:|---:|---:|---:|
|2.0|6|1|15758|341|16099|
|Current full spans|6|1|15758|339|16097|
|Excerpts (800 estimate)|5|1|9815|367|10182|

All paired outcomes tied: 0 wins, 8 ties, 0 losses in each comparison. Six misses in location and one regression per arm. Full-span prompts identical on all eight tasks. Excerpts reduced reported total usage by 36.8% vs 2.0, but also lost visibility, and did **not** show solve lift. This is a different opt-in byte budget, not the default search. With one solve, evidence cannot establish equivalence or generalization. Restricted one-line repairs, public historical tasks, local judge, small reused exploratory panel; not project-level solves. Only hashes, counters, verdicts and model metadata retained in this archive.
