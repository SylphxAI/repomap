# Fewer tokens, no lift over 2.0

[Experiment](../README.md) frozen 68bd7e9; analysis 257ebad. Verify `python3 -B analyze.py | diff -u receipts/summary.json -` from `binding/`. 252 unique arm-task pairs, 1,489 model actions (matches server completed slots), no exclusions. Each entry below gives solves / total tokens, not cost per success.

|Population|2.0|#228|rg|
|---|---:|---:|---:|
|Ambiguous (64), primary|1 / 47,853|1 / 30,435|0 / 61,183|
|Multi (24)|1 / 22,352|1 / 17,899|0 / 27,685|
|Single (40)|0 / 25,501|0 / 12,536|0 / 33,498|
|Simple (20)|3 / 8,732|3 / 8,718|3 / 8,729|
|Pooled (84)|4 / 56,585|4 / 39,153|3 / 69,912|

Primary savings vs 2.0 36.40% [24.24,49.00] and vs rg 50.26% [39.33,60.58] (43 defining modules). Solves vs 2.0 all tied, +0 pp [0,0], vs rg one win, +1.56 pp [0,5.36]. Paired bootstrap intervals describe sample variability, not uncertainty in the oracle or model. No joint improvement. New menus were exact in 33/64 vs 9/64 vs 0/64 (ideal always-edit control), but dropped six required sites across five tasks, so not all token reduction was useful. Each model arm supplied the correct keyword sequence at only 6/148 required sites. **Not** evidence of successful natural bug repair or #225 effects.
