# No development gain from Python argument propagation

[Open Python DEV](https://github.com/SylphxAI/repomap/actions/runs/51641164211) at `a47ab25a4bf8e3f20c55a8a8d60da2a80714a3d8`, bench.yml. [Protocol](../../VALUEFLOW-MODULE.md). See `refs.log` for binary and input hashes. No holdout or Verified use.

Out of 182 issues, All@10 went from 141 native to 134 with formal-parameter propagation (one win, eight losses) and 135 with all parameters collapsed (two wins, eight losses). Both methods dropped from 20 to 18 complete multi-file hits among 40. They selected different sets on 41 issues, with zero wins and one loss for parameter propagation vs collapsed. Even a perfect selector among the offered swaps could add only five over native; the screen required eleven **net**. Reject, no second panel. Slot-aware pass took 44.56 s cumulative to refresh 182 trees and 1.15 s to rank on this runner. Not an interactive edit latency measurement.
