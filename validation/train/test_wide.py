import unittest
import torch
import wide


class Wide(unittest.TestCase):
    def test_partition(self):
        wide.check()
        self.assertEqual(len(wide.PINS),11)
        self.assertFalse(set(wide.GROUPS[0]) & set(wide.GROUPS[1]))
        self.assertEqual(sum(r[0] for r in wide.EXPECTED.values()),1326)

    def test_repeat(self):
        s = torch.arange(20)
        story = (s,-s)
        extra = [(torch.tensor([a]),torch.tensor([-a])) for a in range(25,34)]
        x,y = wide.join(story,extra)
        self.assertTrue(torch.equal(x[20:],torch.arange(25,34)))
        self.assertTrue(torch.equal(x,-y))
        a,b = wide.join(story,extra,control=True)
        self.assertEqual(a.shape,x.shape)
        self.assertTrue(torch.equal(a,-b))
        self.assertTrue(torch.equal(a[:20],s))
        self.assertTrue(a.max()<20)
        self.assertEqual(len(a[20:].unique()),9)
        self.assertTrue(torch.equal(a,wide.join(story,extra,control=True)[0]))
