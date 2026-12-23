# Compare workflows

Start with the question your agent needs to answer. These comparisons use the same tasks within each row. The systems and workloads differ between rows.

| Question | Evidence | What to choose |
|---|---|---|
| Which files usually change together? | Semble found all files on **78/120** fresh tasks, RepoMap 2.0 on 74 and v1 on 71. | Semble led this file-retrieval panel. |
| Which code should I inspect? | RepoMap 2.0 overlapped an edited line on **56/120** tasks, v1 on 52, Semble on 49 and SpannerCG on 13. | Use RepoMap for surrounding code and caller context. Wider spans can increase overlap. |
| Which rows match the patch exactly? | SpannerCG MCP matched both endpoints on **8/120**, RepoMap 2.0 on 3, v1 and Semble on 0. | SpannerCG returned single-line anchors. Exact patch rows differ from complete AST declarations. |
| How do I isolate concurrent edits? | 64 mounted RepoMap processes used 888 MiB private memory vs 8,643 MiB on v1 in the Linux Django test. | Use [one shared snapshot](/guide/snapshots) with a separate checkout per agent. |
| Does retrieval save agent work? | On 12 two-file tasks the primary 2.0 candidate and rg/cat each solved 3. v1 solved 4. A text repeat solved 7. | Test your prompt, output format and tool loop together. |

[Study D methods and uncertainty](/benchmarks#study-d) · [Paired runtime measurements](/benchmarks#systems) · [Agent budget and outcomes](/benchmarks#agent-editing)

## Why do the file results differ?

SWE-bench Verified uses issue reports against 500 existing base commits. The 2.0 release replay retrieved all required paths in ten distinct files on **437/500**, versus 423 for v1 and 362 for Semble. Study D used short change subjects on 24 other projects. The two workloads give different rankings. Neither measures complete issue resolution.

## Where the tools fit

Use a literal search when you already know the exact string. Use [RepoMap context](/guide/surgery) to retrieve a definition, direct callers and likely tests in one request. For compiler-resolved references, supply a [trusted SCIP index](/reference/scip). Use a language-aware refactoring tool for project-wide renames. RepoMap’s CLI edits one anchored definition at a time.
