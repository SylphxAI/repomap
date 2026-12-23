"""Check pool worker budgets without launching engines or fetching corpora."""
import contextlib
import io
import json
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

import bench_shared


class SharedBudgetTests(unittest.TestCase):
    def diagnostic(self, *options):
        def fake_measure(binary, root, env, queries, count, shared, repeat, timeout):
            return dict(mode="shared" if shared else "independent", readers=count,
                        env_threads=int(env["RAYON_NUM_THREADS"]), samples=[], p50_ms=1,
                        warm_qps=1, sum_rss_mib=1, sum_pss_mib=1)

        with tempfile.TemporaryDirectory() as temp:
            corpus = Path(temp)
            (corpus / "rust-analyzer").mkdir()
            output = corpus / "results.json"
            args = ["bench_shared.py", __file__, str(corpus), str(output), "--keywords",
                    "--threads", "3", "--readers", "1", "4", "--pairs", "2", *options]
            with contextlib.ExitStack() as stack:
                stack.enter_context(contextlib.redirect_stdout(io.StringIO()))
                stack.enter_context(patch.object(sys, "argv", args))
                stack.enter_context(patch.object(bench_shared, "verify"))
                stack.enter_context(patch.object(bench_shared.platform, "platform", return_value="test"))
                stack.enter_context(patch.object(bench_shared, "measure", fake_measure))
                stats = dict(files=2, symbols=3, chunks=4, model="")
                stack.enter_context(patch.object(bench_shared.subprocess, "check_output", return_value=json.dumps(stats)))
                bench_shared.main()
            return json.loads(output.read_text())

    @unittest.skipUnless(sys.platform in ("linux", "darwin"), "sharing diagnostic is Unix-only")
    def test_alternating_launches_keep_budgets(self):
        for equal in (False, True):
            data = self.diagnostic(*(["--equal-workers"] if equal else []))
            self.assertEqual(data["equal_workers"], equal)
            self.assertEqual(len(data["runs"]), 8)
            for row in data["runs"]:
                n = row["readers"]
                shared = row["mode"] == "shared"
                per_engine = 3 * n if equal and shared else 3
                self.assertEqual(row["env_threads"], per_engine)
                self.assertEqual(row["rayon_threads_per_engine"], per_engine)
                self.assertEqual(row["engines"], 1 if shared else n)
                self.assertEqual(row["rayon_threads_total"], 3 * n if equal or not shared else 3)
