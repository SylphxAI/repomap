# Learned sites and small windows

Frozen before sampling at `ec74f23`, see [FOCUS.md](../FOCUS.md). A preflight before model readiness stopped before any calls; no queries or repairs repeated. Physical 32 calls: 33,443 prompt + 853 generated tokens. Accounting per workflow charges one shared query per task to each arm.

Arm | Faulty line visible /8 | Pass /8 | Prompt | Generated | Total
---|---:|---:|---:|---:|---:
2.0 |6|1|15758|339|16097
Excerpts |5|1|9815|367|10182
Focused |3|1|8868|369|9237

Each comparison against focused: 8 ties, zero wins and losses. Each control missed the location six times and failed a regression once; focused missed seven locations. Focused used 42.6% fewer total tokens than 2.0 but showed only half as many faulty lines. No evidence of solve lift or equivalence. Small reused historical maintenance panel, one local model, line-replacement judge, not repository-level solves.
