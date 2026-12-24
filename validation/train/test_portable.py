import unittest
import torch
from torch import nn
from portable_fit import update,batches


class Check(unittest.TestCase):
    def test_sizes(self):
        def trial():
            return list(batches([1,0,96],torch.Generator().manual_seed(3840)))
        self.assertEqual(len(trial()),4)
        for (x,y),(a,b) in zip(trial(),trial()):
            self.assertTrue(torch.equal(x,a) and torch.equal(y,b))
            self.assertEqual(len(x),16)
            self.assertEqual(len(y),16)
            self.assertTrue((x==0).all() and (y>0).all() or (y==0).all() and (x>0).all())

    def test_single(self):
        with self.assertRaises(ValueError):
            list(batches([0,5],None))

    def test_virtual(self):
        model = nn.Linear(1,1,bias=False)
        model.weight.data.fill_(2.)
        def evaluate(target,point): return .5*(point['weight']-target).square().sum()
        for meta,first,expected in [(False,-1,2.5),(True,-1,2.475),(True,1.5,1.2375)]:
            update(model,evaluate,(first,0.),meta)
            self.assertAlmostEqual(model.weight.grad.item(),expected,places=6)
            self.assertEqual(model.weight.item(),2.)
