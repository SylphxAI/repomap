import os
import unittest
from dense import inputs, order, Encoder


class Dense(unittest.TestCase):
    def test_owner(self):
        files = {'f':b'def test():\n    a\n    b\n'}
        span = dict(path='f',start=3,owner=[1,3])
        texts, paths = inputs('query',[span,span],files)
        self.assertEqual(paths,['f'])
        self.assertEqual(texts,['query','f\ndef test():\n b\n'])

    def test_change(self):
        for n in range(25):
            same = list(range(min(n,10)))
            self.assertEqual(order([0]*n),same)
            self.assertEqual(order([-i for i in range(n)]),same)
        self.assertEqual(order([0]*10+[1]*3),[*range(8),10,11])

    @unittest.skipUnless('CODE_PATH' in os.environ,'needs pinned model data')
    def test_vectors(self):
        import torch
        e = Encoder(os.environ['CODE_PATH'])
        texts = ['sort names in alphabetical order', 'decode base64 encoded string',
                 'def sort_names(names):\n    return sorted(names)',
                 'def decode_data(data):\n    return base64.b64decode(data)']
        v = e.encode(texts)
        e.cache.clear()
        self.assertTrue(torch.allclose(v,torch.stack([e.encode([t])[0] for t in texts]),atol=1e-5))
        ref = torch.tensor([[.8012,.2330],[.1471,.6883]])
        self.assertTrue(torch.allclose(v[:2]@v[2:].T,ref,atol=.0002))
