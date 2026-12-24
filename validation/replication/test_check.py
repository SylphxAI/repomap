import unittest
import check


class TestReplication(unittest.TestCase):
    def test_exact_requires_matching_path_and_single_interval(self):
        gold = {'dir/a': [[1,2], [5,6]], 'b': [[1,1]]}
        raw = [['a', 1,2], ['dir/a', 1,6], ['b', 1,2]]
        plan = [['a', 1,2], ['dir/a', 5,6], ['b', 1,1]]
        c = check.counters()
        check.pair(c, gold, raw, plan)
        self.assertEqual(c['multi_all10']['ties'], 1)
        self.assertEqual(c['exact']['wins'], 1)
        self.assertEqual(c['multi_exact_all']['caller'], 0)
        self.assertEqual(c['multi_overlap_all']['losses'], 1)
        self.assertEqual(c['multi_line']['baseline'], 1)

    def test_constraints(self):
        raw = [['a', 1,1]]*10 + [['b', 1,1]]
        gold = {'b': [[1,1]]}
        self.assertEqual(check.assess(gold, raw)['exact'], 0)
        self.assertEqual(check.assess(gold, raw)['all10'], 1)
        for plan in (raw[::-1], raw[:10]+[['b',2,2]], [['a',1,2]]+raw[1:]):
            with self.assertRaises(AssertionError):
                check.pair(check.counters(), gold, raw, plan)
        self.assertEqual(check.sign_test(6,0), 0.03125)
