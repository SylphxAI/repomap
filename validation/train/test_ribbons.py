import unittest
import numpy as np
import torch
import lens, ribbons as r


class Ribbons(unittest.TestCase):
    def test_mask(self):
        net = r.Ribbon().eval()
        x = torch.randn(1,32,41)
        n = torch.tensor([17])
        z = net(x,n)[0]
        alone = net(x[:,:17],n)[0]
        torch.testing.assert_close(z[:17],alone,atol=2e-6,rtol=1e-5)
        for i,row in enumerate(z):
            for j,logit in enumerate(row):
                self.assertEqual(logit > -1e5,i+(j if j<=16 else 0)<17)

    def test_labels(self):
        y = r.targets(28,[(2,3),(7,28)])
        self.assertEqual(y[1,1],.5)
        self.assertEqual(y[6,16],.5)
        self.assertEqual(y[27,-2],.5)
        self.assertEqual(y[1,-1],.25)
        self.assertAlmostEqual(float(y.sum()),3.,5)

    def test_utility(self):
        rng = np.random.default_rng(5)
        p = np.tril(rng.random((64,17))[::-1])[::-1]
        p /= p.sum()
        raw = [(15,25),(4,7),(19,29)]
        for cost,val,plan in r.offers(p,raw,[dict(start=1,end=64)]):
            self.assertEqual(len(plan),3)
            self.assertEqual(len(set(plan)),3)
            self.assertEqual(cost,sum(b-a+1 for a,b in plan))
            overlap = exact = 0.
            for i,j in zip(*p.nonzero()):
                if any(a<=i+1+j and b>=i+1 for a,b in plan):
                    overlap += p[i,j]
                if j<16 and (i+1,i+1+j) in plan:
                    exact += p[i,j]
            self.assertAlmostEqual(val,overlap/(1+cost/480)+6*exact)

    def test_fit(self):
        raw = [dict(path=p,start=1,end=3) for p in 'aba']
        features = lens.capture('foo',{p:b'foo\nif x:\n  bar()\n' for p in 'ab'},raw)
        model,data = r.fit([dict(features=features,gold={'b':[(1,2)]})],epochs=2)
        self.assertEqual(data['paths'],1)
        plan = r.predict(model,features,raw,raw)
        self.assertEqual([h['path'] for h in plan],list('aba'))
        self.assertTrue(all(1<=h['start']<=h['end']<=3 for h in plan))
        self.assertEqual(r.predict(model,[],[],[]),[])
