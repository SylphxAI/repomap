"""Require the entire production boundary suite, not just a successful exit."""
from pathlib import Path
import sys

expected = {"exact_map_budget", "fixture_directory_boundary", "resolver_stem_utf8"}
rows = Path(sys.argv[1]).read_text().splitlines()
# Ignore diagnostics, but keep evidence in order so successes cannot be pooled.
events = [row for row in rows if row.startswith(("Checking harness ", "VERIFICATION:-", "Complete -"))]
summary = "Complete - 3 successfully verified harnesses, 0 failures, 3 total."
if len(events) != 2 * len(expected) + 1 or events[-1] != summary:
    raise SystemExit(f"unexpected Kani report: {events}")

remaining = {f"Checking harness {name}..." for name in expected}
for index in range(0, len(events) - 1, 2):
    check, result = events[index:index + 2]
    if check not in remaining:
        raise SystemExit(f"expected a new Kani harness, got: {check}")
    if result != "VERIFICATION:- SUCCESSFUL":
        raise SystemExit(f"expected success for {check}, got: {result}")
    remaining.remove(check)
