# Independent candidate streams

Open development, no training or grid search. Manual `bench.yml` dispatch at this revision. Replay production hybrid retrieval (control checks against [51553380347](results/51553380347/README.md)). Use the same fixed production caps and weights for independent candidate views before joint selection:

* Heading: on long or multiline reports with a distinct heading, add its own lexical chunk list with unit term weights. A pasted log can otherwise push title terms out of a capped query. Not the existing dense or post-selection lexical title scoring.
* Ballot: for non-symbol queries let each chunk stream also vote once per distinct file, in order of first appearance, with the same stream weight. Average total votes and production aggregated chunk scores before path, file BM25 and graph adjustments. This tests agreement between lists on a file even if their best chunks are different.
* Both, with the additional lexical heading list also voting.

Top1, full path coverage at ten distinct paths, multi subset, ceiling in the returned hundred raw hits, paired gains and losses vs control (recovered/evicted: wins/losses due to targets entirely absent in the other raw slate). As before, inclusive and test-excluded views measured separately. No SWE or sealed data. Look for replicated file and multi gains across reports and subjects before investing in hunk and runtime checks. Only the validation harness can select a non-control arm.
