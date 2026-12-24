import unittest
import interventions as i

class Test(unittest.TestCase):
    def rank(self,text,q):
        return i.rank({'a.py':text.encode()},q,['a.py'])

    def test_return(self):
        text='def fun(ok):\n if ok:\n  return False\n else:\n  return True'
        self.assertEqual(self.rank(text,'actual: False\nExpected: True'),(True,[('a.py',2,2),('a.py',3,3)]))
        self.assertEqual(self.rank(text,'actual: False\nExpected: 0'),(True,[('a.py',3,3)]))
        self.assertEqual(self.rank(text,'actual: 0\nExpected: 1'),(True,[]))

    def test_raise(self):
        text='if bad:\n raise m.LookupError(x)'
        self.assertEqual(self.rank(text,'getting LookupError instead of KeyError'),(False,[]))
        self.assertEqual(self.rank(text,'LookupError'),(True,[('a.py',1,1),('a.py',2,2)]))

    def test_skip(self):
        self.assertEqual(self.rank('this is ) syntax','raises ValueError'),(True,[]))
        self.assertEqual(self.rank('def g(): return None','Expected: None\nActual: None'),(False,[]))
