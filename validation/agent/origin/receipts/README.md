# Caller-origin study: reject

[Protocol](../README.md) frozen at 111625c. 119 new targets, 51 packages. Six arms on CPU, fixed greedy Qwen2.5-Coder-7B schedule, 714 responses; type check valid edit plans without running package code. Full `--export --check` replay with matching old/new digests, including retrieval, prompt, source snapshot and compiler checks. See [events](events.json), [panel](panel.json), [digests](meta.json) and [all scores](results.json). Prompts and code not published. Not general software repairs.

**Zero solves in every arm**, even on simple tasks. A failed agent interface, not evidence that the retrieval methods are equivalent. High ambiguity (71 targets / 32 packages):

|arm|all needed visible|menu exactly right|agent chooses exact edit set ignoring arguments|invalid|prompt+output tokens|
|---|---:|---:|---:|---:|---:|
|rg|71|0|0|8|46,672|
|prune|71|8|1|11|36,034|
|matched|32|30|2|5|18,449|
|2.0 trace|24|2|0|5|25,974|
|impact caller|56|38|2|7|21,239|
|sites|56|54|2|7|18,898|

Sites used 27.24% fewer tokens than trace (package percentile interval 11.85–40.30%), 59.51% fewer than rg, 47.56% fewer than prune, **2.43% more** than length matched. Pooled, sites used 32,644 vs trace 40,042 (-18.48%) and rg 63,723 (-48.77%). Even across simple tasks with exact rg menus every time, the agent never chose the exact set. The example answer strings occur 84 times among decoded arguments across arms; most two-position responses provide at most one name. The model was asked to generate names already available syntactically; the menu alone often outperforms the agent. No post-hoc interpretation or correction of responses. Neither a solve gain nor the joint target. Don't infer a shipping decision from menu accuracy.
