import itertools
import unittest
import torch

from lottery_fit import reward


class TestLottery(unittest.TestCase):
    def test_exact_and_gradient(self):
        torch.manual_seed(123)
        x = torch.randn(4,17,dtype=torch.float64,requires_grad=True)
        v = torch.arange(17)[None,:]<torch.tensor([12,14,13,16])[:,None]
        y = torch.zeros((4,18),dtype=torch.uint8)
        for i,k in enumerate([1,3,7,8]):
            y[i,:k+1] = 1
            y[i,int(v[i].sum())-1] = 1
            y[i,-1] = k+2
        for frac in [False,True]:
            r = reward(x,y,v,frac)
            brute = []
            for i,n in enumerate(v.sum(1)):
                subsets = torch.tensor(list(itertools.combinations(range(2,n),8)))
                dist = x[i,subsets].sum(1).softmax(0)
                hits = y[i,subsets].sum(1).double()
                shares = hits/(y[i,-1]-2)
                brute.append((dist*(shares if frac else shares==1)).sum())
            expected = torch.stack(brute).mean()
            torch.testing.assert_close(r,expected)
            torch.testing.assert_close(*[torch.autograd.grad(z,x)[0] for z in [r,expected]])

    def test_skip(self):
        x = torch.zeros((5,12),requires_grad=True)
        v = torch.ones_like(x,dtype=torch.bool)
        v[0,10:] = False
        y = torch.zeros((5,13),dtype=torch.uint8)
        y[:,2] = 1
        y[1,2:11] = 1
        y[2,:3] = torch.tensor([1,0,0])
        y[:,-1] = torch.tensor([1,9,1,2,1])
        r = reward(x,y,v,False)
        self.assertAlmostEqual(float(r.detach()),.8)
        r.backward()
        self.assertEqual(int(x.grad[:-1].count_nonzero()),0)
        self.assertEqual(float(reward(x[:-1].detach(),y[:-1],v[:-1],True)),0.)

    def test_extreme(self):
        x = torch.linspace(-300.,300.,100)[None,:].requires_grad_()
        v = torch.ones_like(x,dtype=torch.bool)
        y = torch.zeros((1,101),dtype=torch.uint8)
        y[0,2:10] = 1
        y[0,-1] = 8
        reward(x,y,v,False).backward()
        self.assertTrue(torch.isfinite(x.grad).all())
