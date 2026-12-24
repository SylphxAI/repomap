# Pre-fix history ablation

[Actions 51539079989](https://github.com/SylphxAI/repomap/actions/runs/51539079989), dispatch `bench.yml` on branch `validation/t3840-reports` at `b8bb4ab`. Compare [the no-history fit](../51535963062) on the same pins. Protocol and input limitations: [issue/README.md](../../issue/README.md). History sees the pre-fix shallow DAG, never the fix itself. The 100-hit distinct path set is unchanged.

Panel | n | Ceiling | All@10 | Multi All@10 | Top1 | MRR | All wins/losses
---|---:|---:|---:|---:|---:|---:|---:
Training reports, five whole-repo folds |472|425|319→328|57→61/151|208→222|.566→.600|19/10
Open DEV reports |82|76|57→58|22→26/43|39→44|.606→.650|6/5
Open DEV subjects |82|74|60→61|24→25/43|43→38|.653→.623|5/4

Arrows compare original order with history model. DEV rows are different queries on the same 82 tasks. Relative to the **no-history** fit this lost one out-of-fold All@10, tied on both DEV panels and traded one single-file report for a multi-file report. Worse top-one and MRR on short subjects. Added cost and history availability requirements are not justified; do not ship. Neither holdout nor Verified evaluated. No agent, hunk or patch claims.
