from collections import Counter
import os
import unittest
import draft as d


class Draft(unittest.TestCase):
    def test_strip(self):
        c=d.novel(['loopNew LOOP new ring ring','Ring a.c loop'], 'loop_new loopNew','trim')
        self.assertEqual(c,{'ring':2})

    def test_slot(self):
        files={str(i):b'' for i in range(15)}
        files['14']=b'def fix_ring(v):'
        r=d.orders('spin',list(files),files,Counter(ring=3))
        self.assertEqual(r['literal'],list(files))
        self.assertEqual(r['draft'][5],'14')
        c=Counter()
        d.compare(c,{'5','14'},r)
        d.compare(c,{'9'},r)
        d.compare(c,{'unknown'},r)
        self.assertEqual((c['queries'],c['draft_won'],c['draft_lost'],c['draft_multi10']),(3,1,1,1))
        self.assertEqual(c['native_extra'],1)

    def test_empty(self):
        c=Counter()
        d.compare(c,{'x'},d.orders('',[],{},{}))
        self.assertEqual(c['draft_all10'],0)

    @unittest.skipUnless('SURPRISE_PATH' in os.environ,'needs pinned model data')
    def test_cache(self):
        m=d.Draft(os.environ['SURPRISE_PATH'])
        texts=['Refuse invalid dates','cal.py\ndef decode_day(date):']
        a=m.expand(texts)
        self.assertGreater(m.tokens,312)
        self.assertTrue(a and not (set(a)&d.words(' '.join(texts))))
        self.assertTrue(a==m.expand(texts))
