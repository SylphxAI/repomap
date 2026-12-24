import unittest
import torch
import numpy as np
import lattice_fit as f
from lattice_data import Index, align, NX


class TestLattice(unittest.TestCase):
    def test_alignment(self):
        docs = Index()
        docs.refresh({'util.go':b'package util', 'call.go':b'func Update() {}'})
        slate = [dict(path=p,x=[1]*53) for p in docs.docs]
        x,m,z = align(docs,([({'update'},['util.go'],0)],{'update':2},{'util.go':1,'call.go':0}),
                      'Update()',slate,[(0,1,1,2,3,4)])
        self.assertEqual((x.shape,m.shape,z.shape),((2,178),(2,2,13),(2,32,33)))
        self.assertEqual(m[1,0,-2],2)
        np.testing.assert_array_equal(z[:,0,11],[0,255])
        np.testing.assert_array_equal(z[:,0,NX],[255,0])

    def setUp(self):
        torch.manual_seed(3840)
        self.x = torch.rand(3,10,178)
        self.m = torch.rand(3,10,8,13)
        self.z = torch.randint(0,256,(3,10,32,33),dtype=torch.uint8)
        self.v = torch.zeros(3,10,dtype=torch.bool)
        self.v[0,:5] = self.v[1,0] = True

    def test_padding_and_self(self):
        x,m,z,v = self.x,self.m,self.z,self.v
        model = f.Ranker('joint').eval()
        model.normalize(x,m,v)
        before = model(x,m,z,v)
        x[~v] = 100
        z[~v] = 0
        m[~f.neighbors(v)] = 100
        model.normalize(x,m,v)
        after = model(x,m,z,v)
        torch.testing.assert_close(before,after)
        torch.testing.assert_close(model(x[:1,:5],m[:1,:5,:5],z[:1,:5],v[:1,:5]),after[:1,:5])
        y = torch.zeros_like(after)
        y[0,2:4] = y[1,0] = 1
        f.loss(after,y,v).backward()
        for p in model.parameters():
            self.assertTrue(torch.isfinite(p.grad).all())

    def test_ablations(self):
        x,m,z,v = self.x,self.m,self.z,self.v
        static = f.Ranker('no_graph').eval()
        file = f.Ranker('no_terms').eval()
        a = static(x,m,z,v)
        b = file(x,m,z,v)
        original = x.clone()
        z[...,28:] = 0
        x[...,54:70] = x[...,123:] = 0
        torch.testing.assert_close(a,static(x,torch.zeros_like(m),z,v))
        torch.testing.assert_close(b,file(original,m,z*0,v))

    def test_metrics(self):
        x,m,z,v,y = map(torch.from_numpy,f.allocate(4))
        v[:,:11] = True
        x[:,0,0] = -2
        x[:,10,0] = 2
        y[:,-1] = torch.tensor([2,1,1,1])
        y[0,0] = y[0,10] = y[1,9] = y[2,0] = 1
        stats = f.screen((x,m,z,v,y),{'joint':lambda x,*args:x[:,:,0]})
        self.assertEqual((stats['native_all10'],stats['joint_all10'],stats['joint_multi10']),(2,2,1))
        self.assertEqual((stats['native_wins'],stats['native_losses']),(1,1))
