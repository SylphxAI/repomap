# Large-scale companion retrieval: gains on subjects only

[Open development run](https://github.com/SylphxAI/repomap/actions/runs/51619099550) at `529fe1cb4c6e9f71bab0b4a6d42380959fb795a4`, [advance rule](../../CONSTELLATION.md). Trained 49,138 slates from 24,580 public history changes in 27 repositories (3,091,646 pairs).

|Panel|Complete files in ten|Paired wins/losses|Multi-file complete|
|---|---:|---:|---:|
|Subjects|222→261/514|43/4|66→99/292|
|Reports|61→59/82|1/3|25→25/43|
|Python|141→139/182|1/3|20→19/40|

**Reject.** In-domain, multi-file complete improves across eleven projects and regresses on none. However removing test paths from scoring on subjects reduces multi-file gain to 53→59/168; subjects are not issues. Neither issue panel clears the gate. No new blind or Verified evaluation. Repeated open screens, no inferential claim.
