import unittest
import numpy as np
from currents import design, signals, static
from intent import build


class Currents(unittest.TestCase):
    def test_activity(self):
        source = build([('fix server',{'a','b'}),('tweaks',{'a'}),('server',{'b','c','d'})])
        stats,rel = signals(source,'server',['a','b','c','other'])
        self.assertEqual(list(stats[:,0]),[2,2,1,0])
        self.assertEqual(list(stats[:,5]),[1,0,0,0])
        self.assertGreater(stats[1,6],stats[0,6])
        self.assertTrue((rel[3]==0).all())
        self.assertEqual(rel[2,1,0],.5)
        self.assertEqual(rel[2,1,4],1)
        self.assertEqual(rel[2,1,6],.5)
        self.assertEqual(rel[2,1,7],1/3)
        self.assertEqual(rel[0,0].sum(),0)

    def test_ablation(self):
        slate = [dict(path=str(i),x=np.arange(53)+i) for i in range(10)]
        links = [(0,2,1,2.1,3,.5),(6,9,0,0,1.5,0)]
        a = design('server',build([]),slate,links)
        b = design('server',build([('server',{'0','2','9'})]),slate,links)
        self.assertFalse(np.array_equal(a[0],b[0]))
        for i,j in zip(static(*a),static(*b),strict=True):
            np.testing.assert_array_equal(i,j)
        x,m = static(*b)
        self.assertEqual(x.shape,(10,119))
        self.assertEqual(m.shape,(10,8,4))
        np.testing.assert_allclose(x[2,-12:-8],[1,3,2.1,.5])
        np.testing.assert_allclose(x[9,-8:-4],[0,1.5,0,0])
        self.assertRaises(ValueError,design,'q',build([]),slate+slate,[])
