import json
import unittest
import numpy as np
import cohesion as c

class TestPair(unittest.TestCase):
    def test_select(self):
        p=np.array([.3,.3,.2,.2])
        joint=np.array([[0,0,.4,0],[0,0,.2,.2],[.4,.2,0,.2],[0,.2,.2,0]])
        self.assertEqual(c.select(p,joint,2,.95)[:2],[2,0])
        self.assertEqual(c.select(p,joint,2,0),[0,1,2,3])

    def test_design(self):
        files=[dict(path=f'{k//2}/a_{k}.rs',x=[0.]*53) for k in range(12)]
        row=dict(core=files,files=files,gold={'0/a_0.rs','0/a_1.rs'},tests=['1/a_2.rs'],pairs=[[[0,1,1,2,3,.2]]]*2)
        model=json.loads(json.dumps(c.fit([row]*8)))
        ids,f=c.view(row,'files')
        x=c.unary(f)
        pair=c.relations(f,row['pairs'][0],ids)
        np.testing.assert_almost_equal(pair[0,1,7],pair[1,0,8])
        p,j=c.posterior(x,pair,model)
        np.testing.assert_almost_equal(p.sum(),1.)
        np.testing.assert_almost_equal(j.sum(),2.)
        np.testing.assert_allclose(j,j.T)
        self.assertFalse(j.diagonal().any())
        order=c.rank(row,'files',model)
        self.assertEqual(order[2],'1/a_2.rs')
        self.assertSetEqual(set(order[:2]),row['gold'])
        row['gold']={}
        self.assertEqual(c.rank(row,'files',model),order)
