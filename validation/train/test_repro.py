import unittest
import repro_data as r


class Source(unittest.TestCase):
    def test_select(self):
        self.assertEqual(r.split(['a.py','tests/test_a.py','b.py']),(['tests/test_a.py'],['a.py','b.py']))
        self.assertEqual(r.split(['src/t.go','t_test.go']),(['t_test.go'],['src/t.go']))
        self.assertFalse(r.split(['tests/t.py','vendor/t.py','b.py']))
        self.assertFalse(r.split(['tests/t.py']))
        self.assertFalse(r.split(['lib.go']))

    def test_hunks(self):
        patch = b'--- 1\n+++ 2\n@@ -1 +1,2 @@ fn\n-stale\n+ok\n+++literal\n@@ -11 +12 @@\n common\n'
        self.assertEqual(list(r.lines(patch)),['ok','++literal','common'])

    def test_exclude(self):
        for i in (1,5,9,13,17,21):
            with self.assertRaises(ValueError):
                r.collect(None,None,None,i)
