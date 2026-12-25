import unittest
import numpy as np
from union_data import expand, features, Index
from collections import Counter


def view(keys,edge=False):
    a = [dict(path=p,x=[j+.5]*53) for j,p in enumerate(keys)]
    return dict(files=a,pairs=[[[0,1,1,2,3,4]] if edge else []])


class Test(unittest.TestCase):
    def test_best(self):
        paths,links,best = expand(view('ab'),[view('cb',True),view('ac'),view('db')])
        self.assertEqual(paths,list('abcd'))
        self.assertEqual(links,[[1,2,1,3,2,4]])
        np.testing.assert_array_equal(best[:,0],[.5,1.5,.5,.5])

    def test_limit(self):
        k = [str(i) for i in range(200)]
        paths,_,_ = expand(view(k[:100]),[view(k[100:])])
        self.assertEqual(paths,k[:132])

    def test_budget(self):
        idx = Index()
        keys = ['a.py','b.py','c.py']
        idx.refresh(dict.fromkeys(keys,b'def f(): pass\n'))
        orders = [keys[1:]]+[None]*10
        paths,(x,m,z,p,peak) = features(idx,([],{},Counter()),'def fn',view(keys[:2]),[view(keys[1:])],orders)
        self.assertEqual(paths,keys)
        self.assertEqual(x[-1,0],100)
        self.assertEqual(x[-1,42],1.5)
        self.assertAlmostEqual(p[-1,0,2],.1)
        self.assertAlmostEqual(p[-1,0,-2],.99)

    def test_truncate(self):
        import union_fit as uf
        import torch
        x,m,z,v,y,p,a = (torch.from_numpy(k) for k in uf.allocate(2))
        v[0,:5] = True
        v[1,:2] = True
        x[0,3:5,0] = 100
        y[:, -1] = 1
        y[0,4],y[1,0] = 1,1
        logits = torch.arange(uf.SLOTS).float().repeat(2,1)
        c = uf.screen((x,m,z,v,y,p,a),lambda *args:logits)
        self.assertEqual((c['outside_selected'],c['native_all10'],c['restricted_all10'],c['union_all10']), (1,1,1,2))
        model = uf.Model()
        model.normalize(x,m,v,a)
        self.assertTrue(torch.isfinite(model(x,m,z,v,p,a)).all())
