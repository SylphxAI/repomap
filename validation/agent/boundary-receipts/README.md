# Local model edits on injected comparison regressions

[Frozen protocol](../BOUNDARY.md) and runner `67e5aca`. Offline Linux CPU, llama.cpp b13678 and Qwen2.5 Coder 7B Instruct Q4_K_M per `serve7.sh`. No training or retries. Every original passed the preflight, every mutant produced a difference, every counted win restored the exact original and passed fresh behavioral probes. `redact_boundary.py` checks all 135 calls and usage before export. No retrieval or inference errors or length stops. Includes all failures.

Arm | Eligible line visible | Invalid action | Different line | Repaired /45 | Prompt | Generated | Total
---|---:|---:|---:|---:|---:|---:|---:
rg definition |29|41|3|1|28,582|818|29,400
RepoMap graph + projection |44|31|6|8|15,226|820|16,046
rg extended + projection |42|33|10|2|60,674|818|61,492

Versus definition, graph won 7, tied 38 and lost 0 with 45.4% fewer total tokens. Versus extended lexical with matched comparison/definition projection, graph won 8, tied 35 and lost 2 with 73.9% fewer total tokens. No guard against choosing an invalid candidate beyond JSON constraints (line must be visible and eligible and the edit must toggle strictness). A short candidate list itself simplifies the problem.

**Narrow workflow result, not a release or general solve-rate result.** Uses the merged binary (`bf30095`) with caller-side selection; not a new binary capability vs 2.0. Named file and API provided; one tool action, small eight-module slice, same-file changes only. Hand-selected, synthetic, related bugs, many malformed choices. Six of eight graph successes came from `statistics`; excluding it gives only 2 vs 1 and 1. In case 14 (zero-based), the generated report labels the input x but references s. Kept in every arm as run. No SWE, blind repository or independent natural defect result implied. See also the [historical run](../seven-receipts) without an improvement and [failed migration trial](../migration-receipts).
