from random import Random
import unittest
import numpy as np

from constellation import Index


class CompanionTests(unittest.TestCase):
    def setUp(self):
        self.files = {f'src/num{i}.rs': b'fn run() { let v = 0; }' for i in range(120)}
        self.files['src/num0.rs'] = b'fn round_trip() { num99() }'
        self.files['src/num99.rs'] = b'fn num99() { round_trip() }'
        self.idx = Index()
        self.idx.refresh(self.files)

    def test_exact_cache(self):
        files = dict(self.files)
        files.pop('src/num0.rs')
        files['src/num99.rs'] = b'\0\0'
        files['src/num5.rs'] = b'fn sample() { run() }'
        self.idx.refresh(files)
        control = Index()
        control.refresh(files)
        self.assertEqual(self.idx.df,control.df)
        self.assertEqual(self.idx.paths,control.paths)
        self.assertNotIn('src/num99.rs',self.idx.paths)
        self.idx.query('sample')
        control.query('sample')
        p = 'src/num5.rs'
        np.testing.assert_array_equal(self.idx.features(p,self.idx.pool(p)),
                                      control.features(p,control.pool(p)))

    def test_candidates(self):
        self.idx.query('run')
        anchor = 'src/num0.rs'
        pool = self.idx.pool(anchor)
        self.assertIn('src/num99.rs',pool)
        self.assertNotIn(anchor,pool)
        self.assertEqual(len(set(pool)),64)
        cases = [('query',('src/num0.rs','src/num99.rs','src/num119.rs'))]
        a,b = list(self.idx.examples(cases, Random(0)))
        for x,y in [a,b]:
            self.assertEqual(y.sum(),2)
            self.assertEqual(x.shape,(64,56))
            self.assertTrue(np.isfinite(x).all())

    def test_predict(self):
        class Strong:
            def logits(self, x):
                return 100*x[:,22]
        base = list(self.files)[:30]
        p = 'src/num99.rs'
        result, extra = self.idx.predict(Strong(),base,'round_trip',set())
        self.assertEqual(result[:5],base[:5])
        self.assertEqual(len(result),10)
        self.assertIn(p,extra)
        self.assertIn(p,result)
        excluded, extra = self.idx.predict(Strong(),base,'round_trip',{p})
        self.assertNotIn(p,excluded+extra)
        self.assertEqual(self.idx.predict(Strong(),[],'',set()),([],[]))
