import math
import unittest
import numpy as np
import torch
import align_data as ad
import align_fit as f


class TestAlign(unittest.TestCase):
    def test_normalize(self):
        self.assertEqual('Some Client 5 Name',ad.normalize('SomeClient_5Name'))
        lines,i = ad.snippet(dict(start=2,end=4),b'alpha\n\ncall api\napi\n',{'api','call','alpha'})
        self.assertEqual(i,3)
        self.assertEqual(lines[0],('alpha',1))

    def test_mark(self):
        line = np.zeros((3,144),np.int32)
        line[2,:4] = [10,11,11,13]
        mat = ad.label(['a','b','c'],[line]*3,{'a':[(11,12)],'b':[]})
        self.assertEqual(mat[0,2,:5].tolist(),[1,2,2,1,0])
        self.assertEqual(mat[1,2,:5].tolist(),[1,1,1,1,0])
        np.testing.assert_array_equal(mat[1],mat[2])
        self.assertTrue((line[2,:4]==[10,11,11,13]).all())

    def test_loss(self):
        a = torch.tensor([[[0.,0.],[0.,-10000.]],[[0.,2.],[0.,2.]]],requires_grad=True)
        b = torch.zeros_like(a,dtype=torch.bool)
        self.assertEqual(f.focus_loss(a,b),0.)
        b[0,:,0] = True
        loss = f.focus_loss(a,b)
        self.assertAlmostEqual(loss.item(),math.log(3),places=6)
        loss.backward()
        self.assertTrue((a.grad[1]==0).all())
        self.assertLess(float(a.grad[0,0,0]),0.)
        self.assertGreater(float(a.grad[0,0,1]),0.)

    def test_mask_and_gradient(self):
        torch.manual_seed(3840)
        enc = f.BertModel(f.BertConfig(vocab_size=128,hidden_size=128,num_hidden_layers=1,
                                num_attention_heads=2,intermediate_size=64),add_pooling_layer=False)
        model = f.Cross(enc).eval()
        x,m,z,v,y = map(torch.from_numpy,f.lf.allocate(3))
        v[:,:5] = True
        v[0,:30] = True
        y[:,-1] = y[:,1] = 1
        pairs = torch.zeros(3,24,3,16,dtype=torch.int32)
        pairs[:,:,0,:4] = torch.tensor([101,102,19,102])
        pairs[:,:,1,2:4] = 1
        pairs[:2,:,2,2] = 1
        full,file,tokens = model(x,m,z,v,*f.inputs(pairs))
        self.assertTrue((tokens[2]==-10000.).all())
        self.assertTrue((tokens[1,5:]==-10000.).all())
        self.assertTrue((tokens[0,:,:2]==-10000.).all())
        self.assertTrue((full[0,24:30]>-10000.).all())
        pairs[0,1,2,2] = 2
        pairs[1,5:,0] = 25
        for a,b in zip(model(x,m,z,v,*f.inputs(pairs)),(full,file,tokens),strict=True):
            torch.testing.assert_close(a,b,rtol=0,atol=0)
        f.train_loss(model,(x,m,z,v,y,pairs)).backward()
        for p in model.parameters():
            self.assertTrue(torch.isfinite(p.grad).all())
        self.assertGreater(float(enc.embeddings.word_embeddings.weight.grad.abs().sum()),0.)
        stats = f.screen((x,m,z,v,y,pairs),model,f.lf.Ranker('joint').eval())
        self.assertEqual(stats['with_token'],1)
        self.assertEqual(stats['align_all10'],3)
