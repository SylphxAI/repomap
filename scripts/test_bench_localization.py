"""Offline checks for the localization runner's model and cache isolation."""
import contextlib
import importlib.util
import io
import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

FILE = Path(__file__).resolve().parents[1] / "bench/localization/localize.py"
spec = importlib.util.spec_from_file_location("localize", FILE)
loc = importlib.util.module_from_spec(spec)
spec.loader.exec_module(loc)


class LocalizationTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.caches = []
        self.manifest = self.root / "manifest.json"
        self.out = self.root / "out.json"
        self.manifest.write_text(json.dumps({
            "dataset": "offline", "revision": "fixture",
            "items": [{"id": "sample", "repo": "sample/repo", "base_commit": "rev",
                       "gold": {"foo.py": [[1, 1]]}}],
        }))

    def index(self, cmd, env, **kwargs):
        self.assertIn("--no-cache", cmd)
        cache = Path(env["REPOMAP_CACHE_DIR"])
        self.assertTrue(cache.is_dir())
        self.caches.append(cache)
        model = "potion-code-16M-v2" if env["REPOMAP_EMBED"] == "1" else ""
        stats = {"files": 1, "cached": 0, "parsed": 1, "model": model}
        return subprocess.CompletedProcess(cmd, 0, json.dumps(stats))

    def shard(self):
        ds = [{"instance_id": "sample", "problem_statement": "sample query"}]
        with patch.object(loc, "load_dataset", return_value=ds), contextlib.redirect_stdout(io.StringIO()):
            return loc.run("new", self.manifest, self.root, self.out, (0, 1), False, [],
                           {"bm25", "semble"}, "before", {"alternate": "wt=2"})

    def test_bad_model_fails_and_removes_cache(self):
        for embed, declared in [(True, ""), (True, "other"), (False, "potion-code-16M-v2")]:
            def wrong(*args, **kwargs):
                proc = self.index(*args, **kwargs)
                proc.stdout = json.dumps({"model": declared})
                return proc
            with patch.object(loc.subprocess, "run", side_effect=wrong), self.assertRaisesRegex(RuntimeError, "model"):
                loc.run_repomap("new", "root", "query", embed)
            self.assertFalse(self.caches[-1].exists())

    def test_shared_variants_use_one_cache_and_cleanup_even_on_query_errors(self):
        paths = []

        def query(binary, root, env, text, tune):
            cache = Path(env["REPOMAP_CACHE_DIR"])
            self.assertTrue(cache.is_dir())
            paths.append(cache)
            if tune:
                raise RuntimeError("failed variant")
            return {"query_ms": 2}, []

        with patch.dict(os.environ, REPOMAP_EMBED="0"), patch.object(loc, "checkout", return_value=self.root), \
                patch.object(loc.subprocess, "run", side_effect=self.index), patch.object(loc, "repomap_query", side_effect=query):
            self.assertFalse(self.shard())
        self.assertEqual(len(set(self.caches)), 3)
        self.assertEqual(paths, [self.caches[0], self.caches[1], self.caches[0], self.caches[2]])
        self.assertFalse(any(p.exists() for p in self.caches))
        row = json.loads(self.out.read_text())["results"][0]
        self.assertEqual(row["methods"]["repomap:alternate"]["error"], "failed variant")
        self.assertEqual(row["methods"]["repomap"]["files"], [])

    def test_checkout_failure_marks_shard_unsuccessful_without_losing_row(self):
        with patch.object(loc, "checkout", side_effect=RuntimeError("unavailable")):
            self.assertFalse(self.shard())
        data = json.loads(self.out.read_text())
        self.assertEqual(data["plan"]["ids"], ["sample"])
        self.assertEqual(data["results"][0]["error"], "checkout: unavailable")
