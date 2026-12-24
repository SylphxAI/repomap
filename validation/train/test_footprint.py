import unittest
import numpy as np
from footprint import lines,design,exposures,WIDTH


class Test(unittest.TestCase):
    def setUp(self):
        self.files = dict(a=b'return limit;', b=b'return extra;',c=b'return whatever;')
        self.row = {k:lines(self.files[k]) for k in ('a','b')}

    def test_transfer(self):
        live,old = design([self.row],'limit',self.files,['a','b','c'],{})
        self.assertEqual(live.shape,(3,WIDTH))
        np.testing.assert_array_equal(live,old)
        self.assertGreater(live[1,8],0)
        self.assertEqual(live[0,8],0)
        self.assertFalse(live[2].any())

    def test_no_resurrection(self):
        known = {}
        one = design([self.row],'limit',self.files,['b'],known)
        self.files['a'] = b'gone'
        live,old = design([self.row],'limit',self.files,['b'],known)
        np.testing.assert_array_equal(old,one[1])
        self.assertEqual(live[0,8],0)

    def test_first_wins_even_off_slate(self):
        rows = [{'a':self.row['a']}, self.row]
        (_,live,old), = exposures(rows,self.files,{'b'},{})
        self.assertEqual(live,old)
        self.assertEqual(list(live),['b'])

    def test_blank(self):
        self.assertFalse(design([],'x',self.files,['a'],{}).any())
        self.assertEqual(lines(b'    value = 42; \r\n\n ; \n   }   '),{b'value = 42;'})
