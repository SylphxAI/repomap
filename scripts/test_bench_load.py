"""Check replay coverage and reject partial results without launching any server."""

import tempfile
import unittest
from pathlib import Path

from bench_load import CLIENTS, plan_for, tasks_for, validate


class LoadTests(unittest.TestCase):
    def test_distinct_prompts_are_balanced_and_rotate(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "django").mkdir()
            (root / "django/forms.py").write_text("".join(f"def apply_field_{i}(): pass\n" for i in range(500)))
            tasks = tasks_for(root, "django")
        self.assertEqual(len(tasks), 480)
        for turn in range(4):
            plan = plan_for("novel", tasks, turn, 60)
            self.assertEqual(sorted(i for ids in plan for i in ids), list(range(480)))
            for ids in plan:
                self.assertEqual(sum(tasks[i]["kind"] == "identifier" for i in ids), 30)
        self.assertNotEqual(plan[0], plan_for("novel", tasks, 0, 60)[0])
        with self.assertRaisesRegex(ValueError, "duplicate prompt"):
            plan_for("novel", tasks[:-1] + tasks[:1], 0, 60)

    def test_repeat_coverage(self):
        tasks = [{"query": str(i)} for i in range(15)]
        plan = plan_for("repeat", tasks, 1, 60)
        self.assertEqual(len(plan), CLIENTS)
        for i, ids in enumerate(plan):
            self.assertEqual(ids[0], i)
            self.assertEqual(sorted(ids), sorted(list(range(15)) * 6))
        with self.assertRaisesRegex(ValueError, "task count"):
            plan_for("repeat", tasks[:-1], 1, 60)

    def test_validate_rejects_missing_empty_or_changed_replies(self):
        plan = plan_for("novel", [{"query": str(i)} for i in range(16)], 0, 2)
        rows = [[{"task": j, "sha256": str(j), "hits": 1, "ms": 0.5} for j in ids] for ids in plan]
        expected = {}
        validate(rows, plan, expected)
        validate(rows, plan, expected)
        self.assertEqual(len(expected), 16)
        with self.assertRaisesRegex(ValueError, "missing client"):
            validate(rows[:-1], plan, expected)
        with self.assertRaisesRegex(ValueError, "missing or out-of-order"):
            validate([rows[0][1:], *rows[1:]], plan, expected)
        for change, error in [
            ({"hits": 0}, "hit count"),
            ({"ms": float("nan")}, "latency"),
            ({"sha256": "other"}, "answer changed"),
        ]:
            changed = [dict(rows[0][0], **change), rows[0][1]]
            with self.assertRaisesRegex(ValueError, error):
                validate([changed, *rows[1:]], plan, expected)
