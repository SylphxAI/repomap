import tempfile
import unittest
from pathlib import Path

from analyze import N, score, check, trial, matched
import measure


def row(i):
    p = 'f000002'
    gold = {p:[[2,3],[8,8]]}
    if i%5 >= 2:
        gold['f000003'] = []
    return dict(id=f'm{i+1:03}',repo=f'r{i//5+1:02}', cohort='ABCDEF'[i//80],gold=gold,
                search=dict(trials=[[[p,1,7],[p,2,11]]]*3,trial_ms=[2]*3,first_ms=1,rss_samples_mib=[3]*4),
                plans=dict(trials=[dict(mosaic=[[p,2,3],[p,8,8]],lexical=[[p,3,3],[p,9,9]])]*3,client_ms=[2]*3))


class TestMarks(unittest.TestCase):
    def test_primary(self):
        data = [row(i) for i in range(5*N)]
        with self.assertRaises(ValueError):
            score(data[:-1])
        out = score(data)['overall']
        self.assertTrue(out['advance'])
        self.assertEqual(out['vs_lexical']['exact']['ci95_pp'],[100,100])
        self.assertEqual(out['vs_native']['multi_exact']['n'],3*N)
        self.assertEqual(out['mosaic']['multi_exact_all'],3*N)
        self.assertEqual(out['mosaic']['multiline_labels'],5*N)
        self.assertEqual(out['shared_files']['all10'],2*N)
        self.assertEqual(out['native']['exact'],0)
        self.assertEqual(out['lexical']['line'],5*N)

    def test_containment(self):
        for fault in [['f000001',2,3],['f000002',7,8],['f000002',4,3]]:
            r = row(0)
            r['plans']['trials'][-1]['mosaic'][0]=fault
            with self.assertRaises(ValueError):
                check(r,0)
        r = row(0)
        r['plans']['trials'][0]['lexical'].pop()
        with self.assertRaises(ValueError):
            check(r,0)

    def test_insertion(self):
        r = row(0)
        r['gold']['f000002']=[]
        self.assertEqual(matched(r,'mosaic')['exact_all'],0)
        r['plans'] = dict(error='TimeoutError')
        check(r,0)
        self.assertEqual(trial(r,'lexical'),[])

    def test_revision(self):
        model = measure.load()
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root/'source.py').write_bytes(b'def work():\n    return 17\n')
            hits = [dict(file='source.py',start=1,end=2)]*11
            got = measure.revise(root,{'source.py':'f000001'},'Check work result',hits,model)
            for k in ('mosaic','lexical'):
                self.assertEqual(len(got[k]),10)
                self.assertTrue(all(1<=a<=b<=2 for p,a,b in got[k]))
