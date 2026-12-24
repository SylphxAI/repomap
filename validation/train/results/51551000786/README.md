# Cross-project short subject transfer (development only)

[Run 51551000786](https://github.com/SylphxAI/repomap/actions/runs/51551000786), `9a12f5e`, see [protocol](../../SUBJECT_DEV.md), training and evaluation programs at run SHA. Number of queries successful for native keyword / plain reranker / +graph reranker:

| Open input | Top 1 | All@10 | Multi All@10 |
|---|---:|---:|---:|
| 1,441 history training (project OOF) |622/684/677|583/820/814|188/393/389 of 851|
| 514 extra history subjects |211/232/234|182/262/263|36/91/92 of 292|
| 82 production-only subjects |43/42/41|60/56/56|24/22/22 of 43|

All@10 is complete file coverage in ten **distinct files**, versus Top 1 finding any file. The plain model gains 80/514 (15.6 pp), with 11 project gains and zero losses on that measure. The extra graph features buy one additional case here but lose six OOF and are not justified. Neither model transfers convincingly to the production-only diagnostic (two project gains and four losses). The input difference matters: these history tasks allow test files in both candidates and gold; the diagnostic has neither. Different projects, time spans and filters confound the contrast. These are commit subjects, not reports, exact edits or solves. No product change, no hybrid model, no sealed results.
