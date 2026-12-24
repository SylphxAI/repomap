import unittest
from cloze import Calls,definitions,parse


class Tests(unittest.TestCase):
    def setUp(self):
        self.idx = Calls()
        self.files = {'src':b'def dotProduct(a,b):\n    return vector multiply',
                      'tests/example.py':b'cosine angular similarity = dotProduct(x,y)'}
        self.idx.refresh(self.files)

    def test_usage(self):
        self.assertEqual(self.idx.rank('angular similarity'),(['src'],[]))
        self.assertEqual(self.idx.rank('vector multiply'),([],['src']))

    def test_mask(self):
        self.assertEqual(self.idx.rank('angular similarity dotProduct'),([],[]))
        self.assertEqual(self.idx.rank('angular product'),([],[]))
        self.assertEqual(self.idx.rank('angular'),([],[]))

    def test_self(self):
        self.idx.refresh({'src':b'def other():\n    return dotProduct(x, y) # cosine angular\n'+self.files['src']})
        self.assertEqual(self.idx.rank('cosine angular')[0],[])

    def test_edit(self):
        self.idx.refresh({'src':self.files['src'], 'tests/example.py':b'cosine angular similarity = other(x,y)'})
        self.assertEqual(self.idx.rank('angular similarity'),([],[]))

    def test_binary(self):
        self.assertEqual(parse(b'\0 cosine angular = dot(x,y)'),((),{}))
        self.assertEqual(definitions(b'public static int Power(int x);'),{b'Power'})
        self.assertEqual(definitions(b'for (i) {'),set())

    def test_homonyms(self):
        self.idx.refresh(dict(self.files,abc=self.files['src']))
        self.assertEqual(self.idx.rank('angular similarity')[0],['abc','src'])
        self.idx.refresh(dict(self.files,**{str(i):self.files['src'] for i in range(8)}))
        self.assertEqual(self.idx.rank('angular similarity')[0],[])
