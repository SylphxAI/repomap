import http.server
import json
from pathlib import Path
import tempfile
import threading
import unittest
import urllib.error

import release_crates as release


def metadata(root):
    core = {"id": "core", "name": "sylphx-repomap-core", "version": "1.5.0", "publish": None,
            "manifest_path": str(root / "crates/repomap-core/Cargo.toml"), "dependencies": []}
    binary = {"id": "binary", "name": "sylphx-repomap", "version": "1.5.0", "publish": None,
              "manifest_path": str(root / "crates/repomap/Cargo.toml"),
              "dependencies": [{"name": "sylphx-repomap-core", "path": str(root / "crates/repomap-core"), "kind": None, "rename": "repomap-core"}]}
    return {"workspace_members": ["binary", "core"], "packages": [binary, core]}


class ReleaseCratesTests(unittest.TestCase):
    def test_only_company_crates_with_compatible_targets(self):
        packages = metadata(release.ROOT)["packages"]
        packages[0]["targets"] = [{"name": "repomap", "kind": ["bin"]}]
        packages[1]["targets"] = [{"name": "repomap_core", "kind": ["lib"]}]
        release.validate_packages(packages)
        packages[0]["targets"][0]["name"] = "sylphx-repomap"
        with self.assertRaisesRegex(ValueError, "preserve"):
            release.validate_packages(packages)
        packages[0]["name"] = "repomap"
        with self.assertRaisesRegex(ValueError, "company-prefixed"):
            release.validate_packages(packages)

    def test_dependency_order_and_cycle(self):
        data = metadata(release.ROOT)
        self.assertEqual([p["name"] for p in release.publish_order(data)], ["sylphx-repomap-core", "sylphx-repomap"])
        data["packages"][1]["dependencies"] = [{"name": "sylphx-repomap", "path": "binary", "kind": None}]
        with self.assertRaisesRegex(ValueError, "cycle"):
            release.publish_order(data)

    def test_staging_adds_current_constraint_without_changing_source(self):
        target = release.ROOT / "target"
        target.mkdir(exist_ok=True)
        with tempfile.TemporaryDirectory(dir=target) as directory:
            root = Path(directory) / "source"
            stage = Path(directory) / "stage"
            data = metadata(root)
            files = {"Cargo.toml": "[workspace]\n", "Cargo.lock": "version = 4\n", "LICENSE": "MIT\n",
                     "crates/repomap-core/Cargo.toml": '[package]\nname = "sylphx-repomap-core"\n',
                     "crates/repomap/Cargo.toml": '[dependencies]\nrepomap-core = { path = "../repomap-core" }\n',
                     "crates/repomap/assets/app.js": "asset", "docs/unused.md": "not packaged"}
            for name, text in files.items():
                path = root / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text(text)
            release.stage_sources(root, stage, data, list(files))
            self.assertIn('version = "=1.5.0"', (stage / "crates/repomap/Cargo.toml").read_text())
            self.assertEqual((root / "crates/repomap/Cargo.toml").read_text(), files["crates/repomap/Cargo.toml"])
            self.assertEqual((stage / "crates/repomap/assets/app.js").read_text(), "asset")
            self.assertFalse((stage / "docs/unused.md").exists())

    def test_constraints_follow_metadata_version_and_reject_unknown_paths(self):
        data = metadata(release.ROOT)
        binary, core = data["packages"]
        core["version"] = "2.0.1"
        text = 'repomap-core = { path = "../repomap-core", version = "1" }\n'
        self.assertIn('version = "=2.0.1"', release.registry_constraints(text, binary, {core["name"]: core}))
        with self.assertRaisesRegex(ValueError, "publishable workspace"):
            release.registry_constraints(text, binary, {})

    def test_sparse_index_and_yanked_versions(self):
        state = {"status": 200, "body": b""}
        seen = []

        class IndexHandler(http.server.BaseHTTPRequestHandler):
            def do_GET(self):
                seen.append((self.path, self.headers.get("User-Agent")))
                self.send_response(state["status"])
                self.send_header("Content-Type", "application/json")
                self.end_headers()
                self.wfile.write(state["body"])

            def log_message(self, format, *args):
                pass

        server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), IndexHandler)
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        self.addCleanup(server.server_close)
        self.addCleanup(server.shutdown)
        index_url = f"http://127.0.0.1:{server.server_port}"

        row = {"vers": "1.5.0", "yanked": False}
        state["body"] = json.dumps(row).encode()
        self.assertTrue(release.indexed("repomap", "1.5.0", index_url=index_url))
        row["yanked"] = True
        state["body"] = json.dumps(row).encode()
        with self.assertRaisesRegex(ValueError, "yanked"):
            release.indexed("repomap", "1.5.0", index_url=index_url)
        state["status"], state["body"] = 404, b""
        self.assertFalse(release.indexed("repomap", "1.5.0", index_url=index_url))
        state["status"], state["body"] = 503, b"unavailable"
        with self.assertRaises(urllib.error.HTTPError) as raised:
            release.indexed("repomap", "1.5.0", index_url=index_url)
        self.assertEqual(raised.exception.code, 503)
        self.assertEqual(seen, [("/re/po/repomap", release.USER_AGENT)] * 4)


if __name__ == "__main__":
    unittest.main()
