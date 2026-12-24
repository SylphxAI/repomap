import unittest
import torch
import numpy as np
import descent_fit as f
from descent_data import trie


class TestPaths(unittest.TestCase):
    def test_compress(self):
        np.testing.assert_array_equal(trie(['a/b/c','a/b/d','b/e/g','b/e/k','b/f']),[5,5,7,7,6,-1,-1,6])
        np.testing.assert_array_equal(trie(['a/b/c','a/b/d']),[-1,-1])
        np.testing.assert_array_equal(trie(['a/b/c']),[-1])

    def test_invalid(self):
        for p in (['a','a'],['a','a/b'],['a/b','a'],['..'],[]):
            with self.assertRaises(ValueError):
                trie(p)
        for p,n in (([0],1),([2,-1,-1],2),([2,2,2],2),([3,3,3,3],3),([-1],2)):
            with self.assertRaises(ValueError):
                f.topology(p,n)

    def test_conditional(self):
        t = [f.topology([3,3,-1,-1],3),f.topology([-1],1),f.topology([-1,-1],2)]
        v = torch.arange(5)<torch.tensor([[3],[1],[2]])
        x = torch.tensor([2.,6.,2.,3.,1.,1.,4.]).log().requires_grad_()
        p = f.path_scores(x,f.combine(t,5),v)
        torch.testing.assert_close(p.exp(),torch.tensor([[.15,.45,.4,0.,0.],[1.,0.,0.,0.,0.],[.2,.8,0.,0.,0.]]))
        (-p[0,0]).backward()
        torch.testing.assert_close(x.grad,torch.tensor([-.75,.75,.4,-.4,0.,0.,0.]))

    def test_training(self):
        torch.use_deterministic_algorithms(True)
        x,m,z,v,y = map(torch.from_numpy,f.lf.allocate(3))
        t = [f.topology([3,3,-1,-1],3),f.topology([-1],1),f.topology([-1,-1],2)]
        v[0,:3] = v[1,0] = v[2,:2] = True
        y[0,1:3] = 1
        y[1,0] = 1
        x.uniform_()
        m.uniform_()
        model = f.Model().eval()
        model.normalize(x,m,v)
        p = model(x,m,z,v,t)
        torch.testing.assert_close(p.exp().sum(1),torch.ones(3))
        a = model(x[:1],m[:1],z[:1],v[:1],t[:1])
        torch.testing.assert_close(a,p[:1])
        self.assertEqual(f.objective(p,y[:,:-1]*0,v).item(),0.)
        f.objective(p,y[:,:-1],v).backward()
        self.assertTrue(all(torch.isfinite(q.grad).all() for q in model.parameters()))
