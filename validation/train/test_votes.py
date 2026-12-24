import unittest
import torch
import votes_fit as v


class TestVotes(unittest.TestCase):
    def test_isolated(self):
        hit = torch.tensor([[[1,1,1,0,0],[0,0,0,1,0]],[[0]*5]*2],dtype=torch.bool)
        w,h = v.votes(hit)
        torch.testing.assert_close(w,torch.tensor([[2/3,2/3,2/3,2.,0.],[0.]*5]))
        self.assertEqual(h.tolist(),[True,False])
        w,h = v.votes(hit,True)
        torch.testing.assert_close(w,torch.tensor([[2/3,2.,2/3,2/3,0.],[0.]*5]))

    def test_buckets(self):
        torch.manual_seed(3840)
        hit = torch.rand(12,100,32)<torch.rand(1,1,32)
        hit[:,:,0] = False
        a,h = v.votes(hit)
        b,j = v.votes(hit,True)
        self.assertTrue(h.equal(j))
        for freq in range(-1,7):
            selected = hit.sum(1).float().log2().floor().clamp(min=-1)==freq
            torch.testing.assert_close((a*selected).sort().values,(b*selected).sort().values)
        torch.testing.assert_close(a.sum(1),hit.any(1).sum(1).float())

    def test_same_weights(self):
        z = torch.zeros(3,10,32,v.f.DM,dtype=torch.uint8)
        z[0,0,0,11] = z[0,1,1,v.f.NX] = 255
        z[1,2,:,11] = z[2,2,:,11] = 255
        valid = torch.arange(10)[None,:]<torch.tensor([[2],[2],[3]])
        candidate = v.Ranker(False)
        baseline = v.f.Ranker('joint')
        baseline.load_state_dict(candidate.state_dict())
        torch.testing.assert_close(candidate.matches(z,valid),baseline.matches(z,valid))

    def test_reporting(self):
        data = tuple(map(torch.from_numpy,v.f.allocate(2)))
        x,_,z,m,y = data
        m[:,:11] = True
        y[:,10] = y[:,-1] = 1
        x[0,10,0] = 1.
        z[0,0,:,11] = 255
        a = v.screen(data,4,{'joint':lambda *args:x[:,:,0],'original':lambda *args:-x[:,:,0]})
        self.assertEqual((a['low'],a['high'],a['high_wins'],a['low_wins']),(3,1,1,0))
