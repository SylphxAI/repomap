"""Offline regressions for the historical localization audit."""
from copy import deepcopy
import json
import unittest

import paired_audit as audit


class PairedAuditTests(unittest.TestCase):
    def setUp(self):
        items = [
            {"id": "one", "repo": "a", "gold": {"a.py": []}},
            {"id": "two", "repo": "b", "gold": {"a.py": [], "b.py": []}},
            {"id": "three", "repo": "b", "gold": {"a.py": []}},
        ]
        self.manifest = {"dataset": "suite", "revision": "pinned", "instances": len(items), "items": items}
        self.results = {"dataset": "suite", "revision": "pinned", "results": []}
        for item in items:
            methods = {}
            for m in audit.METHODS:
                files = [] if m == "repomap" else ["a.py"]
                if m == "repomap" and item["id"] == "two":
                    files = ["a.py", "b.py"]
                methods[m] = {
                    "files": files,
                    "gold_ranks": {g: files.index(g) + 1 if g in files else None for g in item["gold"]},
                }
            self.results["results"].append({**item, "gold": list(item["gold"]), "methods": methods})

    def test_complete_denominator_and_ties(self):
        strata = audit.audit(self.manifest, self.results, draws=100)["strata"]
        single, multi, overall = (strata[k] for k in ("single_file", "multi_file", "all"))
        self.assertEqual([single["n"], multi["n"], overall["n"]], [2, 1, 3])
        self.assertEqual(single["metrics"]["acc@1"]["accuracy"]["repomap"]["hits"], 0)
        self.assertEqual(multi["metrics"]["acc@1"]["impossible_by_file_count"], 1)
        self.assertEqual(multi["metrics"]["acc@1"]["repomap_minus"]["main"]["ties"], 1)
        self.assertIsNone(multi["metrics"]["acc@1"]["repomap_minus"]["main"]["paired_repo_bootstrap_95_pp"])
        scores = overall["metrics"]["acc@5"]
        self.assertEqual(scores["accuracy"]["repomap"], {"hits": 1, "pct": 33.333})
        self.assertEqual(scores["repomap_minus"]["semble"], {
            "wins": 1, "losses": 2, "ties": 0, "delta_pp": -33.333,
            "paired_repo_bootstrap_95_pp": [-100.0, 0.0],
        })

    def test_invalid_run_does_not_score(self):
        for problem in ("missing", "extra", "duplicate", "wrong revision", "repo", "gold",
                        "failed case", "method missing", "method extra", "method failed",
                        "suffix", "duplicate prediction", "boolean rank", "missing ranks"):
            with self.subTest(problem=problem):
                run = deepcopy(self.results)
                rows = run["results"]
                row = rows[0]
                methods = row["methods"]
                result = methods["main"]
                if problem == "missing":
                    rows.pop()
                elif problem == "extra":
                    rows.append({**row, "id": "extra"})
                elif problem == "duplicate":
                    rows[-1] = row
                elif problem == "wrong revision":
                    run["revision"] = "other"
                elif problem == "repo":
                    row["repo"] = "other"
                elif problem == "gold":
                    row["gold"] = ["other"]
                elif problem == "failed case":
                    row["error"] = "checkout failed"
                elif problem == "method missing":
                    del methods["main"]
                elif problem == "method extra":
                    methods["unknown"] = result
                elif problem == "method failed":
                    result["error"] = "failure"
                elif problem == "suffix":
                    result["files"] = ["other/a.py"]
                elif problem == "duplicate prediction":
                    result["files"].append("a.py")
                elif problem == "boolean rank":
                    result["gold_ranks"]["a.py"] = True
                elif problem == "missing ranks":
                    result["gold_ranks"] = {}
                with self.assertRaises(ValueError):
                    audit.audit(self.manifest, run, draws=10)

    def test_duplicate_manifest_or_empty_gold_fails(self):
        for change in ("id", "gold", "count"):
            with self.subTest(change=change):
                manifest = deepcopy(self.manifest)
                if change == "id":
                    manifest["items"][1]["id"] = "one"
                elif change == "gold":
                    manifest["items"][1]["gold"] = {}
                else:
                    manifest["instances"] = 2
                with self.assertRaises(ValueError):
                    audit.validate(manifest, self.results)

    def test_archived_predictions_match_manifest(self):
        manifest = json.loads((audit.HERE / "manifest.json").read_bytes())
        run = json.loads((audit.HERE / "results.json").read_bytes())
        strata = audit.audit(manifest, run, draws=10)["strata"]
        self.assertEqual(strata["all"]["n"], 500)
        self.assertEqual(strata["multi_file"]["n"], 71)
        self.assertEqual(strata["multi_file"]["metrics"]["acc@10"]["impossible_by_file_count"], 1)
        for method in audit.METHODS:
            for metric, values in strata["all"]["metrics"].items():
                self.assertEqual(values["accuracy"][method]["pct"], run["summary"][method][metric])


if __name__ == "__main__":
    unittest.main()
