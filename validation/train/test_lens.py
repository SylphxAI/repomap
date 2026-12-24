from unittest import TestCase
from collections import Counter
import numpy as np
import lens, paired


class TestLens(TestCase):
    def test_mass(self):
        self.assertEqual(lens.next_hit(np.array([.1,.9]),.6,[(1,2)],[])[1],(2,2))
        self.assertEqual(lens.next_hit(np.array([.1,.9]),.6,[(1,2)],[(2,2)])[1],(1,1))
        self.assertEqual(lens.next_hit(np.ones(64)/64,.5,[(1,64)],[])[1],(1,64))

    def test_slate(self):
        files = {str(i):b'foo\n# comment\nreturn 1\n' for i in range(10)}
        files['4']=b'1\n'*2049
        raw = [dict(path=p,start=1,end=2) for p in files]
        x = lens.capture('foo bar',files,raw)
        self.assertEqual(len(x),9)
        gold = {'0': [(3,3)]}
        m = lens.fit([dict(features=x,gold=gold)])
        proposed = lens.predict(m,x,raw)
        paired.update(Counter(),raw,proposed,gold,prefix=True)
        self.assertEqual([h['path'] for h in proposed[:4]],list(files)[:4])
        self.assertEqual(len(proposed),len({tuple(h.values()) for h in proposed}))
        self.assertEqual(proposed[0]['start'],3)
        self.assertEqual(lens.predict(m,[],[]),[])
        self.assertEqual(lens.predict(m,[],[raw[4]]),[raw[4]])
