import unittest
import numpy as np
from unittest.mock import patch
import perturb_data as p


class Probes(unittest.TestCase):
    def test_partition(self):
        views = p.readings('fail\nabc\ndef()\nghi\njkl')
        self.assertEqual(len(views),11)
        self.assertEqual(views[:3],['fail','def()','abc\nghi\njkl'])
        self.assertEqual(views[3::2],['abc','def()','ghi','jkl'])
        for part,other in zip(views[3::2],views[4::2],strict=True):
            self.assertNotIn(part,other)
            self.assertEqual(set((part+' '+other).split()),set('fail abc def() ghi jkl'.split()))

    def test_fence(self):
        views = p.readings('a\n```\nabc\n```\njkl')
        self.assertIn('abc',views[1])
        self.assertEqual('jkl',views[2])

    def test_no_body(self):
        with patch.object(p.cf,'capture',return_value=[dict(files=[dict(path='k')])]) as c:
            rows,probes = p.collect('bin',{},'fail')
        c.assert_called_once_with('bin',{},[('fail',{})],paths_only=True)
        self.assertEqual(probes,[['k']]+[None]*10)
        self.assertEqual(rows,[dict(path='k')])

    def test_agreement(self):
        v = p.design(['a','b','c'],[['b','d','c'],None,[]]+[None]*8)
        np.testing.assert_array_equal(v[:,0,5],[0,1,0])
        np.testing.assert_allclose(v[:,0,2],[.2]*3)
        self.assertTrue(np.all(v[:,1]==0))
        self.assertTrue(np.all(v[:,2,0]==1))
        self.assertTrue(np.all(v[:,2,4]==0))
        self.assertLess(v[0,0,-1],0)
        self.assertGreater(v[1,0,-1],0)
        self.assertEqual(v[2,0,-1],0)


class Encoding(unittest.TestCase):
    def test_pair_permutation_and_heading(self):
        from perturb_fit import Model,torch
        torch.manual_seed(9)
        a = torch.rand(2,7,11,12)
        b = a[:,:,[0,1,2,7,8,3,4,9,10,5,6]]
        model = Model(False)
        torch.testing.assert_close(model.summarize(a),model.summarize(b))
        c = a.clone()
        c[:,:,1:] = 0
        self.assertFalse(torch.equal(model.summarize(a),model.summarize(c)))
        model.heading = True
        torch.testing.assert_close(model.summarize(a),model.summarize(c))
