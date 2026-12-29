import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

import localize


class SummaryTest(unittest.TestCase):
    def test_summary_from_planned_shard(self):
        with TemporaryDirectory() as root:
            manifest, shard, result, docs = [Path(root) / name for name in ('manifest', 'shard', 'out', 'docs')]
            source = {'dataset': 'example', 'revision': 'one'}
            manifest.write_text(json.dumps({**source, 'items': [{'id': 'a', 'gold': ['f']}]}))
            docs.write_text('<!-- LOC:START -->\nold\n<!-- LOC:END -->')
            plan = {**source, 'ids': ['a'], 'shards': 1, 'shard': 0, 'methods': ['repomap']}
            method = {'gold_ranks': {'f': 1}, 'chunk_rank': 1, 'index_ms': 1, 'query_ms': 1}
            row = {'repo': 'demo', 'id': 'a', 'methods': {'repomap': method}}
            shard.write_text(json.dumps({'plan': plan, 'results': [row]}))
            localize.summarize(manifest, result, [shard], docs, '', skip=('keywords', 'bm25', 'semble'))
            self.assertEqual(json.loads(result.read_text())['summary']['repomap']['acc@1'], 100)
            self.assertIn('repomap', docs.read_text())
