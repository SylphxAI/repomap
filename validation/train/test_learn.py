"""Synthetic only. No external data or fixtures."""

from collections import Counter
import gzip
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

import learn


def example(n):
    files = []
    for i in range(12):
        x = {"rank": i + 1, "evidence": int(i == 6)}
        lines = (
            [{"start": j, "end": j + 1, "x": {"signal": int(j == 13)}} for j in range(1, 15)]
            if i < 10
            else []
        )
        files.append({"path": f"private/{i}", "x": x, "lines": lines})
    return {"repo": f"hidden-{n}", "files": files, "gold": {"private/6": [[13, 14]]}}


class Synthetic(unittest.TestCase):
    def test_isolation(self):
        rows = [example(i % 7) for i in range(20)]
        seen = []
        for train, valid in learn.folds(rows):
            self.assertFalse({r["repo"] for r in train} & {r["repo"] for r in valid})
            seen.extend(map(id, valid))
        self.assertCountEqual(seen, map(id, rows))
        with self.assertRaises(ValueError):
            list(learn.folds(rows[:1]))

    def test_metrics_and_missing_candidates(self):
        multi = example(0)
        multi["gold"] = {"private/1": [], "private/5": [[15, 20]]}
        missing = dict(example(0), gold={"absent": [[13, 14]]})
        insertion = dict(example(0), gold={"private/0": []})
        stats = Counter()
        learn.evaluate([multi, missing, insertion, example(0)], learn.fit([]), stats)
        report = learn.report(stats)
        self.assertEqual(report["span_queries"], 3)
        self.assertEqual(report["ceiling"]["exact"], 1 / 3)
        self.assertEqual(report["ceiling"]["overlap"], 2 / 3)
        self.assertEqual(report["learned"]["exact@10"], 0)
        self.assertEqual(report["ceiling"]["all@1"], 0.5)
        self.assertEqual(report["ceiling"]["all"], 0.75)
        for key in ("baseline", "learned"):
            self.assertEqual(report[key]["multi_all@5"], 0)
            self.assertEqual(report[key]["multi_all@10"], 1)
            self.assertEqual(report[key]["all@1"], 0.25)
            self.assertAlmostEqual(report[key]["mrr"], (0.5 + 1 + 1 / 7) / 4)

    def test_span_budget_and_inclusive_overlap(self):
        rows = []
        for start in [10, 11, 12]:
            row = example(0)
            row["files"] = row["files"][:1]
            row["gold"] = {"private/0": [[start, start + 1]]}
            rows.append(row)
        stats = Counter()
        learn.evaluate(rows, learn.fit([]), stats)
        report = learn.report(stats)
        self.assertEqual(report["learned"]["exact@10"], 1 / 3)
        self.assertEqual(report["learned"]["overlap@10"], 2 / 3)
        self.assertEqual(report["ceiling"]["exact"], 1)

    def test_no_candidates(self):
        rows = [{"repo": "hidden", "files": [], "gold": {"absent": []}}]
        stats = Counter()
        learn.evaluate(rows, learn.fit(rows), stats)
        report = learn.report(stats)
        self.assertIsNone(report["learned"]["exact@10"])
        self.assertEqual(report["learned"]["mrr"], 0)
        self.assertEqual(report["ceiling"]["all"], 0)

    def test_file_order_independent_of_spans(self):
        row = example(1)
        model = learn.fit([row])
        paths, _ = learn.rank(row, model)
        for f in row["files"]:
            f["lines"] = []
        self.assertEqual(learn.rank(row, model), (paths, []))

    def test_cli_and_frozen(self):
        with tempfile.TemporaryDirectory() as directory:
            data = Path(directory) / "data.gz"
            model = Path(directory) / "model.json"
            cmd = [sys.executable, "-B", learn.__file__]
            with gzip.open(data, "wt") as stream:
                for n in range(40):
                    print(json.dumps(example(n % 4)), file=stream)
            raw = subprocess.check_output([*cmd, data, model])
            out = json.loads(raw)
            self.assertEqual(out["folds"], 4)
            self.assertEqual(out["queries"], 40)
            self.assertEqual(out["baseline"]["all@1"], 0)
            self.assertEqual(out["learned"]["all@1"], 1)
            self.assertEqual(out["learned"]["exact@10"], 1)
            self.assertIsNone(out["learned"]["multi_all@5"])
            frozen = model.read_bytes()
            for private in (b"hidden-", b"private/"):
                self.assertNotIn(private, raw + frozen)
            self.assertEqual(learn.run(data, model, False), out)
            self.assertEqual(model.read_bytes(), frozen)
            dev = example(42)
            dev["files"][0]["x"]["new"] = 9999
            with gzip.open(data, "wt") as stream:
                print(json.dumps(dev), file=stream)
            with patch.object(learn, "fit", side_effect=AssertionError):
                result = learn.run(data, model, True)
            self.assertEqual(
                result, json.loads(subprocess.check_output([*cmd, "--test", data, model]))
            )
            self.assertEqual(result["mode"], "frozen")
            self.assertEqual(result["learned"]["all@1"], 1)
            self.assertEqual(model.read_bytes(), frozen)


if __name__ == "__main__":
    unittest.main()
