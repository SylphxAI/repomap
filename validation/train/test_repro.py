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


class Fit(unittest.TestCase):
    def test_decision(self):
        import repro_fit as f
        c = dict(queries=1922,joint_all10=1205,native_all10=1108,joint_multi10=230,native_multi10=191,
                 lattice_all10=1196,lattice_multi10=225,sets_all10=1204,sets_multi10=229,
                 subject_all10=1198,subject_multi10=225,native_better=3,native_worse=2)
        self.assertTrue(f.passed(c))
        for k,v in [('subject_all10',1205),('subject_multi10',230),('native_all10',1109),
                    ('native_worse',3),('joint_multi10',229)]:
            self.assertFalse(f.passed({**c,k:v}))

    def test_pair(self):
        import repro_fit as f
        from pathlib import Path
        from tempfile import TemporaryDirectory
        import numpy as np
        with TemporaryDirectory() as root:
            path = Path(root)
            with (path/'0.data').open('wb') as h:
                for n in (3,1):
                    for d in (np.ones((n,f.lf.NODE)),np.ones((n,n,f.lf.EDGE)),
                              np.zeros((n,f.lf.WORDS,f.lf.DM),np.uint8),np.array([1]+[0]*(n-1)+[2])):
                        np.save(h,d,allow_pickle=False)
            meta = path/'0.json'
            meta.write_text('[1,1,"tag"]')
            (a,b),_ = f.load_pairs(path,[0])
            self.assertEqual(int(a[3].sum()),3)
            self.assertEqual(int(b[3].sum()),1)
            self.assertEqual(int(a[4][0,-1]),2)
            self.assertEqual(int(b[4][0,:-1].sum()),1)
            meta.write_text('[1,0,"tag"]')
            with self.assertRaises(ValueError):
                f.load_pairs(path,[0])
