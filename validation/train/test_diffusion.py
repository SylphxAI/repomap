import json
import unittest
import numpy as np
import diffusion as d


class TestWalk(unittest.TestCase):
    def test_external(self):
        files={'a':b'colour moon','b':b'moon glow','c':b'glow dark','d':b'dark'}
        x=d.walk('colour',files,list(files))
        self.assertAlmostEqual(x[0,0],1.)
        self.assertAlmostEqual(x[0,18],0.)
        self.assertGreater(x[1,18],.3)  # includes smoothing on sparse blocks
        self.assertEqual(x[2,18],0.)
        self.assertGreater(x[2,12],0.)
        self.assertEqual(x[3,12],0.)
        np.testing.assert_allclose(d.walk('colour',files,list(files)[::-1]),x[::-1],atol=1.e-8)

    def test_no_anchor(self):
        for files in [{},{'a':b''},{'x':b'fn blank(){}'}]:
            x=d.walk('notpresent',files,list(files))
            self.assertEqual(x.shape,(len(files),24))
            self.assertFalse(x.any())

    def test_model(self):
        files={f'{k}.rs':b'tail' for k in range(12)}
        files['11.rs']=b'fn head(){}'
        def make(long):
            row=dict(core=[dict(path=k,x=[0.]*53) for k in files],
                     files=[dict(path=k,x=[0.]*53) for k in reversed(files)],
                     pairs=[],tests=['1.rs'],long=long)
            d.capture('head',files,row)
            return dict(row,gold={'11.rs'})
        rows=[make(False),make(True)]
        models=json.loads(json.dumps(d.fit(rows*8)))
        for i,r in enumerate(rows):
            del r['gold']
            o=d.order(models[1][i],r,'core',True)
            self.assertEqual(o[0],'11.rs')
            self.assertEqual(o[1],'1.rs')
            self.assertEqual(sorted(o),sorted(files))
