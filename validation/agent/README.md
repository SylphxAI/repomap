# Local paired service repairs

One offline CPU model, 15 synthetic Python service tickets, 60 generated files (including similarly named methods, views and event loggers). No external tasks or repository code as model input. This measures a narrow two-turn search-and-repair workflow, not unrestricted coding or general agent performance.

## Run

From `validation/agent`, run `bash serve.sh` in a separate terminal (first-time downloads verified by SHA-256; server runs offline). Build the two release executables from the `REFS` in `trials.py` and place at the listed `BINS` paths. Use ripgrep 13, Python 3.11. With an idle local server:

```sh
python3 -u trials.py .local/paired
python3 trials.py .local/paired --summary
```

Use a new output directory for a new run. On interruption, use the same path to resume with the same manifest, **only after the previous writer has exited**. Completed calls including failures are not retried. `manifest.json` identifies scripts, binaries, model and tickets. `raw.jsonl` is append-only, including model requests/responses, CLI outputs, retrieved context, latencies and verdicts. The summary command reads only the receipts.

## Protocol

- Generate **one** query per issue; share the actual assistant message across three branches. Rotate execution order by ticket. The model sees neither labels nor hidden tests. No query rewrites except trimming whitespace and outer backticks. Use no embeddings.
- `rg`: case-insensitive fixed-string OR of query words. Order matching files by descending distinct query words present, path as tie-break. RepoMap: first unique files from 12 requested hits in returned order. Read up to three complete files for each arm. Even empty results go to the model unless the tool failed.
- Ask for one file and one replacement return expression. Require the retrieved target, output format, bounded expression language and exact type/value on a deterministic private input grid. Judge expressions as data; model output never runs as code. No repair retries. Keep all failures in the denominator.
- Report actual llama.cpp usage (prompt plus completion, including cached prompt tokens as reported), charging each branch its query and fix. Physical total counts the shared query only once. Latencies in ms include model HTTP round trips plus search/read, not fixture setup or grading. Shared prefix caching and cold/warm CLI state confound timing; not a controlled throughput test.
