from collections import Counter
from unittest import TestCase
from paired import update

class TestPaired(TestCase):
    def test_scoring(self):
        counts = Counter()
        hit = dict(path='x',start=1,end=10)
        point = dict(path='x',start=3,end=3)
        update(counts, [hit], [point], {'x': [(3,3),(7,8)], 'y': [(3,3)]})
        self.assertEqual(counts['exact_wins'], 1)
        self.assertEqual(counts['proposed_exact_multi_any'], 1)
        self.assertEqual(counts['proposed_exact_all_old'], 0)
        self.assertEqual(counts['raw_overlap_labels'], 2)
        self.assertEqual(counts['proposed_overlap_labels'], 1)
        update(counts, [hit], [point], {'x': []})
        self.assertEqual(counts['eligible'], 1)
        with self.assertRaises(ValueError):
            update(counts, [hit], [], {'x': [(3,3)]})
