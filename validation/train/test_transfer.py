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

    def test_graph_ablation(self):
        import short
        from copy import deepcopy
        files = [{'path': str(i), 'x': {'score_ratio': 1/(i+1)}} for i in range(12)]
        before = transfer._design(files)[1]
        files[-1]['x']['graph_0'] = 1.
        self.assertTrue((before == transfer._design(files)[1]).all())
        self.assertEqual(transfer._design(files, True)[1].shape[1],before.shape[1]+16)
        row = dict(gold=['11'], files=files, repo='a')
        rows = [deepcopy(row) for _ in range(5)]
        models = short.fit(rows)
        s = short.bench(models, rows)
        self.assertEqual(s['info'], dict(graph_positive=5, graph_signal=5, over_ten=0))
        self.assertEqual(s['graph']['base_all10'],0)
        self.assertEqual(s['graph']['model_all10'],5)
        self.assertEqual(s['graph']['project_wins'],1)
