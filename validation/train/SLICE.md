# Do existing behaviors locate implementation files?

Manual bench.yml. Open Python DEV (182 reports); source and report only. No test or repository code executed. No training. Project lexical matches from test functions to implementation paths through static AST calls and imports, at most four hops, discounting coverage shared with same-fixture peers and common code. This is a proxy only: aliases and dynamic dispatch may resolve incorrectly, unparseable and >512 KiB files are skipped. Cached syntax summaries keyed on path and SHA256 continue only for identical files from the last snapshot.

Use the same rank combiner and metrics as INTENT.md, but slice votes instead of history. Require +5pp complete @10, increased multi-file complete, no top-one loss before further investigation. Check potential expansion beyond native slate and disclose empty predictions.
