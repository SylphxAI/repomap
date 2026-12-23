"""Paired-run integrity checks require no model or binary."""
import copy
import unittest

from bench_pair import summarize
from bench_search import ndcg, rank_of


class PairTests(unittest.TestCase):
    def setUp(self):
        costs = dict(wall_ms=10, cpu_ms=20, rss_mib=1)
        row = dict(side="base", stats={"files": 4}, populate=costs, warm=costs,
                   mcp_first_ms=30, search=[dict(ms=i, query=str(i), sha256="aa", ndcg10=0.5) for i in range(1,21)])
        self.rows = [row, dict(copy.deepcopy(row), side="candidate")]

    def test_quantiles_and_changed_answer(self):
        stats = summarize(self.rows)
        self.assertEqual(stats["base"]["p95_ms"],19)
        self.assertEqual(stats["candidate"]["p50_ms"],10.5)
        self.assertFalse(stats["changed_answers"])
        self.rows[1]["search"][0]["sha256"] = "bb"
        self.assertEqual(summarize(self.rows)["changed_answers"],["1"])

    def test_partial_and_different_corpus(self):
        for k in ("search","stats"):
            row = copy.deepcopy(self.rows)
            row[1][k].clear()
            with self.assertRaises(ValueError):
                summarize(row)

    def test_span_and_single_gain_per_rank(self):
        hits = [{"file":"src/foo.py","start":9,"end":12}]
        self.assertEqual(rank_of(hits, {"path":"foo.py","start_line":12,"end_line":15}), 1)
        self.assertIsNone(rank_of(hits, {"path":"foo.py","start_line":13,"end_line":15}))
        self.assertEqual(ndcg([1,1],2),ndcg([1],2))
        self.assertLessEqual(ndcg([1,1],2),1)
