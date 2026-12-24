import unittest
import highlight as h


class TestMarks(unittest.TestCase):
    def test_strict(self):
        c = h.empty()
        raw = [['dir/a',2,9]]*10+[['b',1,1]]
        gold = {'dir/a':[[4,6]], 'b':[[1,1]]}
        p = dict(mosaic=[['dir/a',4,6]]*10, lexical=[['dir/a',4,4]]*10)
        self.assertEqual(h.record(c,gold,raw,p), dict(native=80, lexical=10, mosaic=30))
        for t in c.values():
            self.assertEqual(t['multi_all10']['ties'],1)
            self.assertEqual(t['exact']['wins'],1)
            self.assertEqual(t['multi_exact_all']['caller'],0)
        for fault in [['a',4,6],['dir/a',4,10],['dir/a',3,2]]:
            p['mosaic'][5] = fault
            with self.assertRaises(AssertionError):
                h.record(c,gold,raw,p)
