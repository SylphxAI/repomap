"""Require the entire production boundary suite, not just a successful exit."""
from pathlib import Path
import sys

expected = {"exact_map_budget", "fixture_directory_boundary", "resolver_stem_utf8"}
rows = Path(sys.argv[1]).read_text().splitlines()
checks = [row for row in rows if row.startswith("Checking harness ")]
results = [row for row in rows if row.startswith("VERIFICATION:-")]
summaries = [row for row in rows if row.startswith("Complete -")]
if sorted(checks) != sorted(f"Checking harness {name}..." for name in expected):
    raise SystemExit(f"unexpected Kani obligations: {checks}")
if results != ["VERIFICATION:- SUCCESSFUL"] * len(expected):
    raise SystemExit(f"failed or missing Kani results: {results}")
if summaries != ["Complete - 3 successfully verified harnesses, 0 failures, 3 total."]:
    raise SystemExit(f"unexpected Kani completion: {summaries}")
