# Conditioning a code LM on the issue did not help

[Open DEV screen](https://github.com/SylphxAI/repomap/actions/runs/51606970947) at `2016f286a7024676a3fa8e3d45ac1f7a1f7663a0`; see [SURPRISE.md](../../SURPRISE.md) there for the advance rule. Raw output and build hashes alongside. Re-run the manual bench.yml at that revision.

| Complete at ten | Native | Two-challenger rule | Paired wins / losses | Multi only | NLL gain order alone |
|---|---:|---:|---:|---:|---:|
| Reports (82) | 61 | 59 | 0 / 2 | 25 → 24 of 43 | 36 |
| Python (182) | 141 | 142 | 2 / 1 | 20 → 20 of 40 | 104 |

Even an oracle selecting swaps from the top two challengers could rescue only 2 and 4 cases, respectively. Neither panel cleared +5 pp. The simulation also added ~12 seconds/query on this CPU. Reject. No blind evaluation or product change.
