# Local Qwen2.5-Coder-7B trial (exploratory replication)

Freeze before any 7B chat calls. Same eight real maintenance defects, issue prompts, two-turn loop, corpus, grading controls, no retries and limitations as REAL.md. This small panel has **already** measured a floor (no solves) with 1.5B; not a new independent sample or Study D+. No new prompt or case selection based on 7B outputs. We test an opt-in workflow, not an engine-wide effect.

Use the exact launcher serve7.sh and code seven.py. Changes from historical.py:

* Official Q4_K_M 7B with a constrained JSON repair response, converted to the identical restricted line judge; one query (40 generated tokens) and three repair calls (96 each) per issue. Unchanged temperatures and seeds. No code executed from archives or generations.
* `old` is 2.0 f1ae924; `current` uses c2f5823. Both receive the first four unique symbol spans up to 6500 bytes as before. `excerpts` uses **the same** c2f5823 with `search --tokens 800`, i.e. about half the byte ceiling (3200 bytes plus CLI newline), verified numbered source. Same query, 12 ranked hits requested in all arms, no follow-up reads. Binary names `.local/old` and `.local/excerpts` respectively. Use separate target dirs for the two locked release builds, see seven.REFS. Stage the same archives as REAL.md.
* Primary: repairs out of eight, paired W/L/T vs 2.0 and excerpts vs current full spans. Secondary: visible faulty lines, failure reasons, prompt/completion and total usage including the shared query charged per arm; report physical usage separately. Keep every attempt and no efficiency-win interpretation on solve losses or missing usage. No timing claims. Exploratory, one model, local CPU. The model may have seen the public upstream sources and fixes in training.

Run `python3 -m unittest -v test_historical`, launch `bash serve7.sh` on an isolated local worker, then `python3 -u seven.py run`; use `python3 seven.py summary` on the completed run and `python3 redact_history.py .local/seven seven-receipts` before archiving results. No public raw code or transcripts.
