import unittest
import numpy as np
import torch
from tissue import Index,SLOTS,WORDS,NX,ND
from tissue_fit import objective,Ranker,screen


class TestTissue(unittest.TestCase):
    def test_slate(self):
        a,b = Index(),Index()
        files = {f'{i}.go':b'package x' for i in range(81)}
        a.refresh(files)
        del files['3.go']
        files['4.go'] = b'func GetFlag() {}'
        a.refresh(files)
        b.refresh(files)
        q = 'GetFlag() crash'
        paths,x,m = a.slate(q)
        for u,v in zip((paths,x,m),b.slate(q),strict=True):
            np.testing.assert_array_equal(u,v)
        self.assertEqual(len(paths),SLOTS)
        self.assertEqual(paths[0],'4.go')
        self.assertTrue(m[0,:,19].any())
        self.assertTrue(np.all(x[:,0]))

    def test_mask(self):
        model = Ranker()
        x = torch.randn(2,SLOTS,ND)
        x[:,:,0] = 0
        x[0,:20,0] = 1
        m = torch.randint(0,256,(2,SLOTS,WORDS,NX),dtype=torch.uint8)
        m[0,:,-2:,-1] = 0
        before = model(x,m)
        m[0,20:] = m[1] = 0
        m[0,:,-2:] = 0
        after = model(x,m)
        torch.testing.assert_close(before,after)
        y = torch.zeros(2,SLOTS)
        y[0,1:3] = 1
        loss = objective(after,y,x[:,:,0].bool())
        loss.backward()
        for p in model.parameters():
            self.assertTrue(torch.isfinite(p.grad).all())

    def test_accounting(self):
        x = torch.zeros(4,SLOTS,ND)
        x[:,:11,0] = 1
        x[:,0,1] = 1
        x[:,:10,5] = 1
        y = torch.zeros(4,SLOTS+1,dtype=torch.uint8)
        y[0,9:11] = y[1,0] = y[2,3] = 1
        y[:,-1] = torch.tensor([2,1,1,1])
        stats = screen((x,torch.zeros(4),y),{'terms':lambda x,m:-x[:,:,1]})
        self.assertEqual((stats['queries'],stats['multi'],stats['all_in_slate']),(4,1,3))
        self.assertEqual((stats['lexical_all10'],stats['skip_tests_all10']),(2,2))
        self.assertEqual((stats['terms_multi10'],stats['lexical_wins'],stats['lexical_losses']),(1,1,1))
