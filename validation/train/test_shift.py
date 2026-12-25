from unittest import TestCase
from shift_eval import build, partition, placebo, shifted


class Shift(TestCase):
    def test_cells(self):
        paths = list(range(24))
        tests = {2,3,11,12}
        ten = [0,1,3,5,6,7,10,12,20,21]
        self.assertAlmostEqual(placebo(paths,ten,tests,{0,2,4,5,12,23}),.5*(3/15)*.5*.5)
        self.assertEqual(placebo(paths,ten,tests,{2,3}),0.)
        self.assertEqual(placebo(paths,ten,tests,{1,24}),0.)
        self.assertEqual(placebo([0],[0],{0},{0}),1.)
        self.assertEqual(partition(paths,tests),[0,1,4,5,6,7,8,9,10,13])

    def test_shift(self):
        src = build([('fix flow',['a','c','e']),('undo',['b'])])
        docs,_,touches = shifted(src,list('abcd'),{'b'})
        self.assertEqual(docs[0][1],list('cde'))
        self.assertEqual(docs[1][1],['b'])
        self.assertEqual(touches['d'],1)
        self.assertEqual(src[2]['d'],0)
