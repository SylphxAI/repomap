"""Synthetic only. No benchmark inputs or stored results are loaded."""
import json
from pathlib import Path
import tempfile
import unittest

import verified_probe as v


def result(gold, spans):
    return dict(v.localize.score(gold, spans), index_ms=1, ready_ms=2, query_ms=3)


class ProbeTests(unittest.TestCase):
    def test_exact_distinct_files_not_raw_span_positions(self):
        gold = {'a': [[2, 3]], 'b': [[7, 9]]}
        spans = [['a', 1, 2]] * 10 + [['b', 7, 9]]
        m = v.evaluate(result(gold, spans), gold)
        self.assertTrue(m['all5'] and m['line5'])
        self.assertFalse(m['raw10'] or m['exact'])
        self.assertTrue(v.evaluate(result(gold, spans[::-1]), gold)['exact'])
        self.assertFalse(v.evaluate(result(gold, [['src/a', 2, 3]]), gold)['top1'])
        self.assertFalse(v.evaluate(result(gold, []), gold)['hit10'])
        bad = result(gold, spans)
        bad['gold_ranks']['a'] = 2
        with self.assertRaises(AssertionError):
            v.evaluate(bad, gold)

    def test_full_pairs_only(self):
        gold = {'a': [[1, 2]], 'b': [[5, 6]]}
        ids = [f'private-{i}' for i in range(500)]
        items = [dict(id=i, repo='fixture', gold=gold) for i in ids]
        manifest = dict(dataset='x', revision='y', items=items, instances=len(ids))
        methods = dict(main=result(gold, []), repomap=result(gold, [['b', 5, 6], ['a', 1, 1]]))
        rows = [dict(id=i, repo='fixture', gold=sorted(gold), methods=methods) for i in ids[:20]]
        plan = dict(dataset='x', revision='y', methods=v.METHODS, ids=ids, shard=0, shards=25)
        data = dict(plan=plan, results=rows)
        totals = v.aggregate(manifest, data, 0)
        self.assertNotIn('private-', json.dumps(totals))
        with tempfile.TemporaryDirectory() as d:
            folder = Path(d)
            for i in range(25):
                part = dict(shard=i, manifest=v.PIN, provenance='test', totals=totals)
                path = folder / f'counts-{i}.json'
                path.write_text(json.dumps(part))
            self.assertEqual(v.merge(folder)['totals']['all10']['wins'], 500)
            path.unlink()
            with self.assertRaises(AssertionError):
                v.merge(folder)
        rows.pop()
        with self.assertRaises(ValueError):
            v.aggregate(manifest, data, 0)
