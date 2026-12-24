from collections import Counter
import unittest
import direction as d
import direction_model
import direction_eval


class Test(unittest.TestCase):
    def test_alignment(self):
        a = b'alpha\n'*60
        b = a+b'current_flag = false\n'
        c = a+b'current_flag = true\n'
        row, = d.train_rows('expected flag',b,c,[(60,1,60,1)])
        self.assertNotEqual(row[1],row[2])
        self.assertEqual(len(row[-1]),6)
        self.assertNotIn(row[1],row[-1])
        self.assertEqual(list(d.train_rows('flag',a,c,[(60,0,60,1)])),[])
        cfg = [direction_model.fit([row]*8,directional=u) for u in (False,True)]
        files = {'a':a,'c':c,'b':b'','dup':a}
        cache = d.Cache(cfg)
        orders, = d.order(files,cache,['flag'])
        self.assertEqual(len(cache.blobs),3)
        self.assertEqual(len(orders),3)
        self.assertEqual(orders[0][0],'c')
        self.assertTrue(all(set(o)==files.keys() for o in orders))
        self.assertEqual(orders,next(d.order(files,cache,['flag'])))

    def test_recovery(self):
        base = list('abcdefghij')
        evidence = ['k']+base[:3]+list('lmnopqrstuvwxyz')
        c = Counter()
        direction_eval.tally(c,{'a','k'},base,[base,evidence,evidence])
        self.assertEqual(c['control_all10'],0)
        self.assertEqual(c['direction_absent_wins'],1)
        self.assertEqual(c['direction_multi10'],1)
