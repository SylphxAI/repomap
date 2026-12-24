import unittest
import transfer
from collections import Counter


class Check(unittest.TestCase):
    def test_metrics_and_unseen_gold(self):
        files = [{'path': str(i), 'x': {'score_ratio': 1/(i+1)}} for i in range(12)]
        rows = [dict(gold=labels, files=files, repo='a') for labels in [['0'],['0','10'],['2','12']]]
        counts = Counter()
        transfer.evaluate(transfer.fit(rows),rows,counts)
        s = transfer.summarize(counts)
        self.assertEqual([s[k] for k in ('queries','multi','ceiling','ceiling_multi','base_all10','base_multi10','base_top1')], [3,2,2,1,1,0,2])
        self.assertAlmostEqual(s['base_mrr'],(2+1/3)/3)
