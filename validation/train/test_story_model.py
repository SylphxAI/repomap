import unittest
import numpy as np
import story_features as sf
import story_model as sm


class Matching(unittest.TestCase):
    def test_slate(self):
        files = {f'src/k{i}.py':b'def remove(): return size()' for i in range(129)}
        idx = sf.Index()
        idx.refresh(files)
        idx.slate('remove size()')
        files['src/k102.py'] = b'def parseInts(): return None'
        del files['src/k20.py']
        idx.refresh(files)
        fresh = sf.Index()
        fresh.refresh(files)
        q = 'cannot run parseInts()\n`parseInts` returns unexpected values'
        paths,x,pairs = idx.slate(q)
        self.assertEqual(len(paths),96)
        self.assertEqual(paths[0],'src/k102.py')
        for a,b in zip((paths,x,pairs),fresh.slate(q),strict=True):
            np.testing.assert_array_equal(a,b)
        z = sm.stack(x,pairs,np.zeros(len(paths)))
        for k in range(8):
            pairs[k,k,:] = np.nan
        np.testing.assert_array_equal(z,sm.stack(x,pairs,np.zeros(len(paths))))
        self.assertTrue(np.all(np.isfinite(z)))

    def test_prefix_and_cap(self):
        base = list(map(str,range(100)))
        paths = list(map(str,range(96)))
        decided = sm.blend(base,paths,np.arange(96)*10.)
        self.assertEqual(decided,base[:3]+base[8:10]+paths[-5:][::-1])
        self.assertEqual(sm.blend(base[:2],paths,np.ones(96)),base[:2])
