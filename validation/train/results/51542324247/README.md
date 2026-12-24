# Independent file and exact-range transfers

[Actions 51542324247](https://github.com/SylphxAI/repomap/actions/runs/51542324247), `bench.yml` on `validation/t3840-reports` at `fad074a`. [Protocol and limitations](../../issue/README.md); see refs.log for versions and digests. Both experiments use the same captures. **Do not combine gains.** DEV panels share changes and projects; subjects are diagnostics, not independent samples.

## File order

Panel | n | Ceiling | All@10 | Multi All@10 | Top1 | MRR | All wins/losses
---|---:|---:|---:|---:|---:|---:|---:
Training reports, five whole-repo folds |472|425|319→348|57→69/151|208→240|.566→.630|34/5
Open DEV reports |82|76|57→61|22→25/43|39→42|.606→.642|7/3
Open DEV subjects |82|74|60→58|24→24/43|43→38|.653→.627|5/7

Arrows compare original search order with the view model. Versus the [fit without views](../51535963062), +19 out-of-fold and +3 DEV report All@10, but −3 on subjects. Encouraging for longer queries only; not evidence of a universal win.

## Region estimates **without** file reranking

Panel | Eligible | Exact any | Multi exact any | Overlap any | Multi overlap any | Exact all | Overlap all
---|---:|---:|---:|---:|---:|---:|---:
Training reports, five whole-repo folds |472|21→31|10→16/151|209→184|87→78/151|7→8|97→79
Open DEV reports |70|6→7|6→7/41|35→33|25→23/41|0→0|13→13
Open DEV subjects |70|5→14|4→9/41|40→40|24→24/41|0→2|16→15

Arrows compare raw hits to point/region choices. Eligible requires old-side intervals; `all` ignores pure insertions. Multi counts changed paths, not paths with old-side intervals. On reports, more exact hits but worse overlap, again. No product, unseen, Verified, agent or solve claim.
