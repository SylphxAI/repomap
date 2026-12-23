#!/usr/bin/env python3
"""Re-score the stored full localization run offline, without executing a search.

Run from the repository root with
    python3 bench/localization/paired_audit.py > quality-history.json
    python3 -B -m unittest discover -s bench/localization -p 'test_paired_audit.py'

Acc@k counts an issue only if every existing gold path occurs verbatim among
the first k distinct file predictions. The denominator includes empty searches
and issues with more than k gold files. Invalid or missing cases abort the audit.
The rank table from the original suffix-based scorer is checked separately.

Intervals describe sensitivity to the repository mix. For each stratum, draw
as many repositories as observed, with replacement, keeping each sampled repo's
issues and both predictions together. Recompute the issue-weighted difference.
With few, unevenly represented repositories these exploratory percentile
intervals can be unstable. They do not adjust for multiple comparisons.

This is historical evidence only. Do not tune on Verified. No fresh inference,
timing comparison, patch correctness, or claim about other languages or newer
binaries follows from this report.
"""
import argparse
from collections import defaultdict
import hashlib
import json
from pathlib import Path
import random


HERE = Path(__file__).resolve().parent
METHODS = ("repomap", "main", "repomap-keywords", "bm25", "semble")
KS = (1, 5, 10)
SEED = 12345
DRAWS = 10_000


def keyed(items):
    result = {}
    for item in items:
        key = item["id"]
        if not isinstance(key, str) or not key or key in result:
            raise ValueError(f"missing or duplicate id {key!r}")
        result[key] = item
    return result


def valid_paths(paths):
    return (isinstance(paths, list)
            and all(isinstance(p, str) and p for p in paths)
            and len(set(paths)) == len(paths))


def validate(manifest, run):
    """Return each issue's earliest exact all-file hit within the stored top 10."""
    expected = keyed(manifest["items"])
    actual = keyed(run["results"])
    if (not expected or len(expected) != manifest["instances"] or actual.keys() != expected.keys()
            or any(run[k] != manifest[k] for k in ("dataset", "revision"))):
        raise ValueError("dataset, revision or full manifest coverage mismatch")
    rows = []
    for key, item in expected.items():
        row, gold = actual[key], item["gold"]
        if (not isinstance(gold, dict) or not gold or not valid_paths(list(gold))
                or not item["repo"] or row["repo"] != item["repo"]
                or not valid_paths(row["gold"]) or set(row["gold"]) != set(gold)
                or "error" in row or set(row["methods"]) != set(METHODS)):
            raise ValueError(f"{key}: failed case, unexpected methods, repo or gold paths")
        ranks = {}
        for method in METHODS:
            result = row["methods"][method]
            files = result.get("files")
            reported = result.get("gold_ranks")
            if ("error" in result or not valid_paths(files) or len(files) > max(KS)
                    or not isinstance(reported, dict) or reported.keys() != gold.keys()
                    or any(r is not None and (type(r) is not int or not 1 <= r <= 100)
                           for r in reported.values())):
                raise ValueError(f"{key}/{method}: invalid file predictions or ranks")
            pos = {path: i for i, path in enumerate(files, 1)}
            # Any disagreement includes suffix hits: fail closed rather than
            # publishing two subtly different definitions under the same label.
            for path, rank in reported.items():
                if pos.get(path) != (rank if rank and rank <= max(KS) else None):
                    raise ValueError(f"{key}/{method}: exact top-ten rank mismatch for {path}")
            ranks[method] = max(pos.get(path, max(KS) + 1) for path in gold)
        rows.append((item["repo"], len(gold), ranks))
    return rows


def interval(by_repo, draws):
    """Paired percentile bootstrap over repository-level (wins-losses, n)."""
    if len(by_repo) < 2:
        return None
    rng = random.Random(SEED)
    samples = []
    for _ in range(draws):
        diff = n = 0
        for delta, count in rng.choices(by_repo, k=len(by_repo)):
            diff += delta
            n += count
        samples.append(100 * diff / n)
    samples.sort()
    return [round(samples[int((draws - 1) * q + 0.5)], 3) for q in (0.025, 0.975)]


def compare(rows, k, draws):
    n = len(rows)
    scores = {m: sum(r[m] <= k for _, _, r in rows) for m in METHODS}
    pairs = {}
    for method in METHODS[1:]:
        totals = defaultdict(lambda: [0, 0])
        wins = losses = 0
        for repo, _, ranks in rows:
            d = (ranks["repomap"] <= k) - (ranks[method] <= k)
            wins += d > 0
            losses += d < 0
            totals[repo][0] += d
            totals[repo][1] += 1
        pairs[method] = {
            "wins": wins, "losses": losses, "ties": n - wins - losses,
            "delta_pp": round(100 * (wins - losses) / n, 3),
            "paired_repo_bootstrap_95_pp": interval([totals[r] for r in sorted(totals)], draws),
        }
    return {
        "impossible_by_file_count": sum(size > k for _, size, _ in rows),
        "accuracy": {m: {"hits": hits, "pct": round(100 * hits / n, 3)} for m, hits in scores.items()},
        "repomap_minus": pairs,
    }


def audit(manifest, run, draws=DRAWS):
    rows = validate(manifest, run)
    strata = {}
    for name, group in (("all", rows), ("single_file", [r for r in rows if r[1] == 1]),
                        ("multi_file", [r for r in rows if r[1] > 1])):
        strata[name] = {
            "n": len(group),
            "repositories": len({row[0] for row in group}),
            "metrics": {f"acc@{k}": compare(group, k, draws) for k in KS} if group else {},
        }
    return {
        "dataset": manifest["dataset"], "revision": manifest["revision"],
        "historical_evaluation": run.get("evaluation"),
        "definition": "Every existing gold file in the first k distinct exact paths. All cases retained.",
        "uncertainty": {
            "unit": "repository", "draws": draws, "seed": SEED,
            "method": "Paired percentile bootstrap of issue-weighted accuracy differences in percentage points.",
        },
        "limitations": [
            "Saved predictions only. No rerun, timing or patch correctness assessment.",
            "Few uneven repository clusters. Exploratory intervals without multiplicity adjustment.",
            "The archived builds do not represent current releases. Never tune on Verified.",
        ],
        "strata": strata,
    }


def main():
    parser = argparse.ArgumentParser(description="Audit saved full localization predictions offline.")
    parser.add_argument("--manifest", type=Path, default=HERE / "manifest.json")
    parser.add_argument("--results", type=Path, default=HERE / "results.json")
    args = parser.parse_args()
    sources = {"manifest": args.manifest.read_bytes(), "results": args.results.read_bytes()}
    try:
        result = audit(json.loads(sources["manifest"]), json.loads(sources["results"]))
    except (KeyError, TypeError, ValueError, AttributeError) as exc:
        parser.error(f"invalid audit input ({exc})")
    result["sha256"] = {key: hashlib.sha256(data).hexdigest() for key, data in sources.items()}
    print(json.dumps(result, indent=2, allow_nan=False))


if __name__ == "__main__":
    main()
