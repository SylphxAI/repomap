# Training from pre-fix issue text

[Actions 51535963062](https://github.com/SylphxAI/repomap/actions/runs/51535963062), branch `validation/t3840-reports`, code `b0e8913`. Replay the dispatch of `bench.yml` at this commit. `issue/README.md` documents the selection and time checks. Replaying requires the public reports to be unchanged and available. See `refs.log` for binary and input digests.

`transfer.py` learns file and conditional companion choices; no names, labels or corpus vocabulary in learned parameters. Each task uses 100 raw hits, keeping distinct files. All@10 requires every gold file within ten paths. Top1 and reciprocal rank need only a first relevant file. Ceiling counts tasks with all files in this candidate set, not in ten. Counts compare original order → model order.

Panel | n | Ceiling | All@10 | Multi All@10 | Top1 | MRR | All wins/losses
---|---:|---:|---:|---:|---:|---:|---:
Training reports, five whole-repo folds |472|425|319→329|57→61/151|208→215|.566→.591|17/7
Open DEV reports |82|76|57→58|22→25/43|39→44|.606→.643|5/4
Open DEV subjects |82|74|60→61|24→25/43|43→39|.653→.637|4/3

DEV uses the full fitted model. The same 82 tasks contribute to both DEV rows; do not pool. Subject lines are a diagnostic, not prospective reports. This is a small partial transfer at best: two fewer single-file report successes, net one additional report success, and worse top-one and MRR on subjects. Not enough to ship. No unseen blind or Verified evaluation, no hunk or patch claims. Source-only filtered snapshots and absent tests narrow scope.
