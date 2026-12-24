from unittest import TestCase
from collections import Counter
import numpy as np
import lens, regions, scope


class TestScope(TestCase):
    def test_feature_roundtrip(self):
        lines=['alpha','beta','gamma']
        q='alpha beta'
        want = lens.features(lines,q,{'alpha','beta'},Counter(q.split()),set(),[(2,3)])
        self.assertEqual(want.dtype, np.uint8)
        self.assertEqual(want.shape, (3,41))
        r,=lens.capture(q,{'a':'\n'.join(lines).encode()},[dict(path='a',start=2,end=3)])
        np.testing.assert_array_equal(regions._matrix(*r[1:])*32,want)
        self.assertGreater(want[0,0],0)
        self.assertEqual(want[2,0],0)
        self.assertEqual(want[2,-3],max(want[:,0]))

    def test_budget(self):
        raw = [dict(path=p,start=1,end=2,owner=[1,4]) for p in ['a','b','a']]
        files = dict(a=b'1\n2\n3\nreturn 42',b=b'1\n2\n3\n4')
        packed=lens.capture('return 42', files, raw)
        model=dict(coef=[15]+[0]*40,singleton=.7)
        proposed=scope.predict(model,packed,raw,raw)
        self.assertEqual([h['path'] for h in proposed],['a','b','a'])
        self.assertEqual(proposed[0]['start'],4)
        self.assertNotEqual(proposed[0],proposed[2])
        self.assertEqual(proposed[1]['end'],4)
        self.assertEqual(scope.predict(model, [], raw, raw), raw)

    def test_range_guard(self):
        spans=scope.choices(np.array([.01,.01,.98]),.9,1,[dict(start=1,end=2)])
        self.assertEqual(spans,[(1,1)])
