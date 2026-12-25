import io
import json
import unittest
import numpy as np
import jointline as j
from jointline_data import record


def hit(path,a,b):
    return dict(path=path,start=a,end=b)


class Test(unittest.TestCase):
    def setUp(self):
        self.data = {'a':b'code\nsharedX(false)\n','b':b'sharedX(query)\ntrue\n'}
        self.raw = [hit('a',1,2), hit('a',2,2), hit('b',1,2)]

    def test_alignment(self):
        g,x = j.encode(self.data,self.raw,'query',[])
        self.assertEqual(g,[[('a',0),('a',1)],[('a',1)],[('b',0),('b',1)]])
        self.assertEqual(x.shape,(5,j.TOTAL))
        np.testing.assert_array_equal(x[:,j.LOCAL],[0,1,1,1,0])
        self.assertGreater(x[1,j.LOCAL+4],0)
        self.assertEqual(x[3,j.LOCAL+4],0)
        _,x0 = j.encode(self.data,self.raw[:2],'query',[])
        self.assertFalse(x0[:,j.LOCAL:].any())
        np.testing.assert_array_equal(x0[:,:j.LOCAL],x[:3,:j.LOCAL])

    def test_change(self):
        event = {'a':({b'sharedX(false)'},{b'sharedX'}),'b':(set(),{b'query'})}
        _,x = j.encode(self.data,self.raw,'query',[event])
        z = x[:,-j.PAST:]
        np.testing.assert_array_equal(z[:,0],[0,1,1,0,0])
        np.testing.assert_array_equal(z[:,5],[1,0,0,0,0])
        np.testing.assert_array_equal(z[1,:5],[1,1,1,1,0])
        self.assertEqual(z[3,7],1)

    def test_marks(self):
        g,x = j.encode(self.data,self.raw*2,'query',[])
        m = j.project(g,x[:,j.LOCAL-5])
        self.assertEqual(m[:3],[hit('a',1,1),hit('a',2,2),hit('b',1,1)])
        self.assertEqual(m[-1],hit('b',2,2))
        with self.assertRaises(ValueError):
            j.project(g,np.zeros(11))

    def test_empty(self):
        g,x = j.encode({},[],'',[])
        self.assertEqual(j.project(g,[]),[])
        f = io.BytesIO()
        record(f,[],g,x,{'unseen':[(1,2)]})
        f.seek(0)
        self.assertEqual(json.loads(f.readline())['gold'],[[0,[[1,2]]]])
        self.assertEqual(np.load(f,allow_pickle=False).shape,(0,j.TOTAL))

    def test_scoring(self):
        import jointline_fit as jf
        f = io.BytesIO()
        g,x = j.encode(self.data,self.raw,'query',[])
        record(f,self.raw,g,x,{'a':[(2,2)],'b':[(1,2)]})
        f.seek(0)
        raw,groups,x,gold = jf.read(f)
        y = jf.labels(groups,gold)
        np.testing.assert_array_equal(y,[0,1,1,0,0])
        c = jf.Counter()
        jf.update(c,raw,gold,{'joint':j.project(groups,y)})
        self.assertEqual(c['joint_exact_multi_any'],1)
        self.assertEqual(c['joint_exact_multi_all_old'],0)
        self.assertEqual(c['native_exact_labels'],2)
