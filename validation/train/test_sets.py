from itertools import combinations
import unittest
import torch

import sets_fit as f


class TestSets(unittest.TestCase):
    def setUp(self):
        torch.manual_seed(120)
        self.a = torch.randn(4,4,5,dtype=torch.double,requires_grad=True)
        self.b = torch.randn(4,33,dtype=torch.double,requires_grad=True)
        self.v = torch.arange(5)<torch.tensor([[5],[4],[2],[0]])
        self.y = torch.tensor([[1,0,1,1,0],[1,1,0,0,0],[1,0,0,0,0],[0]*5])
        self.size = torch.tensor([3,2,7,1])

    def test_brute(self):
        pred = f.distribution(self.a,self.b,self.v)
        _,w,p,q = pred
        torch.testing.assert_close(p.exp().sum((1,2))+q.exp(),torch.ones_like(q))
        self.assertTrue(torch.isneginf(p[1,:,4:]).all())
        exact = f.likelihood(pred,self.y,self.size)
        for r,n in enumerate([5,4]):
            total = 0.
            for i in range(1,n+1):
                denom = sum(w[r,:,list(c)].prod(1) for c in combinations(range(n),i))
                for c in combinations(range(n),i):
                    joint = (p[r,:,i-1].exp()*w[r,:,list(c)].prod(1)/denom).sum()
                    total = total+joint
                    if self.y[r,list(c)].sum()==i==self.size[r]:
                        torch.testing.assert_close(joint.log(),exact[r])
            torch.testing.assert_close(total+q[r].exp(),torch.ones_like(total))
        torch.testing.assert_close(exact[2:],q[2:])

    def test_gradient(self):
        def loglik(a,b):
            return f.likelihood(f.distribution(a,b,self.v),self.y,self.size)
        self.assertTrue(torch.autograd.gradcheck(loglik,(self.a,self.b)))
        loglik(self.a,self.b).sum().backward()
        self.assertFalse(self.a.grad[2:].count_nonzero())
        self.assertFalse(self.a.grad[1,:,4].count_nonzero())

    def test_no_underflow(self):
        a = torch.full((1,4,100),-25.)
        a[:,0,0] = 25.
        a.requires_grad_()
        b = torch.zeros(1,33,requires_grad=True)
        mask = torch.ones(1,100,dtype=torch.bool)
        gold = torch.arange(100)[None,:]>=92
        log_p = f.likelihood(f.distribution(a,b,mask),gold,torch.tensor([8]))
        self.assertTrue(torch.isfinite(log_p).all())
        log_p.sum().backward()
        self.assertTrue(torch.isfinite(a.grad).all() and torch.isfinite(b.grad).all())

    def test_batched(self):
        model = f.Sets()
        args = torch.rand(4,5,178),torch.rand(4,5,5,13),torch.randint(0,256,(4,5,32,33)),self.v
        model.normalize(args[0],args[1],self.v)
        d,aux = model(*args)
        obj = .5*f.loss(aux,self.y,self.v)-f.likelihood(d,self.y,self.size).mean()
        obj.backward()
        for p in model.parameters():
            self.assertTrue(torch.isfinite(p.grad).all())
