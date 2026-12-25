import itertools
import math
import unittest
import torch
from survival_fit import action_loss


class ActionTests(unittest.TestCase):
    def test_partition_and_gradient(self):
        for gold in [{0,3},{2,5,7,9},set(range(2,10))]:
            with self.subTest(count=len(gold)):
                s = torch.linspace(-1,1,16,dtype=torch.float64,requires_grad=True)
                valid = torch.arange(len(s))<13
                y = torch.tensor([int(i in gold) for i in range(len(s))]+[len(gold)])
                actual = action_loss(s[None],valid[None],y[None])
                paths = [(0,1)+p for p in itertools.combinations(range(2,13),8)]
                ok = torch.tensor([gold.issubset(p) for p in paths])
                scores = s[torch.tensor(paths)].sum(1)
                expected = scores.logsumexp(0)-scores[ok].logsumexp(0)
                torch.testing.assert_close(actual,expected)
                grads = [torch.autograd.grad(loss,s)[0] for loss in (actual,expected)]
                torch.testing.assert_close(*grads)
                self.assertEqual(grads[0][:2].abs().sum(),0)

    def test_skip(self):
        s = torch.zeros(3,12)
        valid = torch.ones_like(s,dtype=torch.bool)
        valid[0,9:] = False
        y = torch.zeros(3,13,dtype=torch.uint8)
        y[:, -1] = 1
        y[0,4],y[1,0] = 1,1
        self.assertIsNone(action_loss(s,valid,y))
        y[2,2] = 1
        self.assertAlmostEqual(float(action_loss(s,valid,y)),math.log(10/8))

    def test_extreme(self):
        s = torch.full((2,100),-80.,requires_grad=True)
        valid = torch.ones_like(s,dtype=torch.bool)
        y = torch.zeros(2,101,dtype=torch.uint8)
        y[:,2:10],y[:,-1] = 1,8
        values = torch.cat([s[:,:10],-s[:,10:]],dim=1)
        loss = action_loss(values,valid,y)
        loss.backward()
        self.assertGreater(float(loss.detach()),400.)
        self.assertTrue(torch.isfinite(s.grad).all())
