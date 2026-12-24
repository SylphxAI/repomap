# Constellation public training pins

`constellation_pins.PINS` uses the `training.PINS` tuple format. Use the full commit IDs, not the tags. The 14 independent owners include 10 Python selections, two Rust, one Go and one TypeScript. Suffixes apply across the whole tree, including tests. NetworkX is a graph algorithms library, not network protocol software.

| Repository | Release tag | Commit date | Commits at tag | Files | Bytes |
|---|---|---|---:|---:|---:|
| Textualize/textual | v3.0.0 | 2025-03-27 | 11733 | 955 | 4155875 |
| bokeh/bokeh | 3.7.3 | 2025-05-12 | 20778 | 1201 | 4954188 |
| clap-rs/clap | v4.5.40 | 2025-06-09 | 8595 | 322 | 2438152 |
| dask/dask | 2025.5.1 | 2025-05-20 | 9565 | 365 | 5840832 |
| gohugoio/hugo | v0.147.8 | 2025-06-07 | 9074 | 857 | 5422807 |
| ibis-project/ibis | 10.5.0 | 2025-04-18 | 9589 | 553 | 5306026 |
| networkx/networkx | networkx-3.5 | 2025-05-29 | 7996 | 671 | 6499814 |
| optuna/optuna | v4.4.0 | 2025-06-12 | 19374 | 375 | 2415942 |
| pola-rs/polars | py-1.30.0 | 2025-05-21 | 12574 | 661 | 7195127 |
| pygments/pygments | 2.19.2 | 2025-06-21 | 7004 | 399 | 4711716 |
| recharts/recharts | v3.0.0 | 2025-06-22 | 3776 | 540 | 3870389 |
| scikit-image/scikit-image | v0.25.2 | 2025-02-18 | 14269 | 536 | 3827571 |
| typst/typst | v0.13.1 | 2025-03-07 | 3598 | 322 | 3685601 |
| vega/altair | v5.5.0 | 2024-11-23 | 3828 | 398 | 4650345 |

## Checks

- Resolved public release tags with `training.git` and `ls-remote --tags`, preferring the peeled `^{}` ref. Matched each SHA against GitHub's tag tree and checked the commit date. Public GitHub repository metadata showed non-forks, not archived, each with over 2,000 stars.
- GitHub's tag-page commit counts indicate history size, **not** verified first-parent depth or usable training yield. No history fetch, checkout, retained upstream source or product benchmark. File counts and byte totals are from untruncated GitHub recursive trees at the pins: count each matching path with type `blob` and mode starting `100`, summing its `size`. Earlier snapshots can differ.
- Run `python3 -B constellation_pins.py` here for offline inventory, digest and case-insensitive owner checks. The test extends `subject_dev.check_pins()` temporarily, checking existing training and public DEV owner names, and checks `python_dev.panel.ROOTS` explicitly. Known SWE-bench owners were avoided by prior knowledge only; no benchmark datasets, labels or blind inputs were consulted.
