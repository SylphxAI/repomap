import unittest
import numpy as np
import atlas_data as a


class Blocks(unittest.TestCase):
    def test_tail_and_neighbors(self):
        s = a.Source(b'x\n'*16+b'def getItem(x):\n')
        q = type('Q',(),dict(words=[b'getitem',b'item'],weight=[2,1]))
        b,h,k = s.select(q)
        self.assertEqual(k.tolist(),[4,1,2,3,0])
        self.assertEqual(b[0].tolist(),[3,1,3,3])
        self.assertEqual(b[3].tolist(),[0,0,0,3])
        self.assertFalse(b[4:].any())
        self.assertEqual(np.count_nonzero(h[:,0]),5)
        self.assertEqual(a.label(k,[(4,5),(18,18)])[:5].tolist(),[1,1,0,0,1])

    def test_last_bit(self):
        q = type('Q',(),dict(words=[b'none']*31+[b'actual'],weight=[1]*32))
        b,h,k = a.Source(b'\n'*(a.BANDS*4)+b'actual').select(q)
        self.assertEqual(int(b[0,1]),2**31)
        self.assertEqual(k[0],a.BANDS)
        self.assertEqual(h[:,0].sum(),a.BANDS*255)
        b,h,k = a.Source(b'').select(q)
        self.assertFalse(h.any() or b.any() or len(k))


import torch
import atlas_fit as f


class Joint(unittest.TestCase):
    def setUp(self):
        torch.manual_seed(3840)
        torch.use_deterministic_algorithms(True)
        self.net = f.Atlas().eval()
        self.z = torch.randint(0,256,(3,6,32,33),dtype=torch.uint8)
        self.b = torch.zeros((3,6,4,4),dtype=torch.int32)
        self.b[0,0,1] = torch.tensor([3,1,1,-2147483645])
        self.b[0,3,2,3] = 97
        self.s = torch.zeros((3,6,4,a.SHAPE),dtype=torch.uint8)
        self.s[0,:4,:3,0] = 255
        self.s[1,0,0,0] = 255
        self.v = torch.ones(3,6,dtype=torch.bool)
        self.v[0,3:] = False

    def test_pool_agrees_with_dense(self):
        actual = self.net.pool(self.z,self.b)
        mask = ((self.b.unsqueeze(-1)&self.net.bits)!=0).float()
        words = self.net.word(self.z[...,:28].float()/255.).view(3,6,32,4,8)
        states = torch.einsum('bfkcw,bfwcd->bfkwd',mask,words)
        torch.testing.assert_close(actual,torch.cat([states.sum(3),states.amax(3)],-1))

    def test_padding_and_gradient(self):
        model,z,v,b,s = self.net,self.z,self.v,self.b,self.s
        points,h = model.locate(z,v,b,s)
        self.assertFalse(h[2].any())
        self.assertFalse(h[~v].any())
        self.assertFalse(h[1,1:].any())
        s[~v] = 255
        b[~v] = -1
        torch.testing.assert_close(model.locate(z,v,b,s),(points,h))
        x = torch.rand(3,6,178)
        m = torch.rand(3,6,6,13)
        scores,l = model(x,m,z,v,b,s)
        y = torch.zeros_like(scores)
        y[0,0] = 1
        t = torch.zeros_like(l)
        t[0,0,1] = 1
        (f.lf.loss(scores,y,v)+.5*f.location_loss(l,t)).backward()
        for p in model.parameters():
            self.assertTrue(torch.isfinite(p.grad).all())

    def test_objective(self):
        t = torch.zeros(3,2,4)
        l = torch.rand_like(t)
        self.assertEqual(f.location_loss(l,t).item(),0.)
        t[0,1,2:] = 1
        torch.testing.assert_close(f.location_loss(l,t),-l[0].flatten().log_softmax(0)[-2:].mean())
        self.assertFalse(self.net.pool(self.z,self.b*0).any())
