# No solved cross-file refactors

[Protocol](../MIGRATE.md), code at `9caa96a`. All 60 requests returned usage; no retrieval errors. No retries on this panel. An earlier launch was interrupted by runner loss without accessible outputs; after restoration a server readiness check also failed before any tasks. This is the complete replacement run, not a replication. All 20 independent AST positive, no-op and missing-file controls passed before requests. `python3 -B redact_migrate.py` checks the private capture, prints counts and exports only verdicts, visibility, usage and commitments.

|Arm|Visible /20|Pass /20|Invalid|Wrong file set|Bad occurrence|Input|Output|Total|
|---|---:|---:|---:|---:|---:|---:|---:|---:|
|Contextual rg|20|0|12|5|3|16985|2017|19002|
|RepoMap + filter|16|0|8|5|7|4374|460|4834|
|rg + filter|20|0|8|3|9|4643|660|5303|

All ties (0/20/0 W/T/L vs each alternative). `Invalid` includes IDs absent from the returned table. These calls didn't even get to the tree comparison with valid edits spanning all files. The 74.6% lower total token use relative to contextual rg shrinks to 8.8% with the matching client focus filter and four tasks lose visibility. **Not evidence of efficiency on successful tasks, graph superiority, bug resolution, or an improvement over 2.0.** The ID:occurrence protocol did not work for this 7B model even at full visibility. No post-hoc reinterpretation of invalid choices.
