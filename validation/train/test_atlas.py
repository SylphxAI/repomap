import unittest
import numpy as np
import atlas_data as a


class Blocks(unittest.TestCase):
    def test_tail_and_neighbors(self):
        s = a.Source(b'x\n'*16+b'def getItem(x):\n')
        q = type('Q',(),dict(words=[b'getitem',b'item'],weight=[2,1]))
        b,h,k = s.select(q)
        self.assertEqual(k.tolist(),[4,1,2,3,0])
        self.assertEqual(b[0].tolist(),[3,1,3,3])
        self.assertEqual(b[3].tolist(),[0,0,0,3])
        self.assertFalse(b[4:].any())
        self.assertEqual(np.count_nonzero(h[:,0]),5)
        self.assertEqual(a.label(k,[(4,5),(18,18)])[:5].tolist(),[1,1,0,0,1])

    def test_last_bit(self):
        q = type('Q',(),dict(words=[b'none']*31+[b'actual'],weight=[1]*32))
        b,h,k = a.Source(b'\n'*(a.BANDS*4)+b'actual').select(q)
        self.assertEqual(int(b[0,1]),2**31)
        self.assertEqual(k[0],a.BANDS)
        self.assertEqual(h[:,0].sum(),a.BANDS*255)
        b,h,k = a.Source(b'').select(q)
        self.assertFalse(h.any() or b.any() or len(k))
