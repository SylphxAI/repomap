import os
import unittest
import surprise


@unittest.skipUnless('SURPRISE_PATH' in os.environ,'needs pinned model data')
class Surprise(unittest.TestCase):
    def test_padding_and_cache(self):
        import torch
        s=surprise.Surprise(os.environ['SURPRISE_PATH'])
        texts=['sort names in alphabetical order', 'a.py\ndef sort_names(names):\n    return sorted(names)',
               'b.py\ndef decode_data(data):\n    return base64.b64decode(data)']
        self.assertEqual(s.score(texts[:1]),[])
        scores=s.score(texts)
        self.assertEqual(len(scores),2)
        with torch.inference_mode():
            seq=[[5],[76,77,78]]
            prefix=[50256,82,74]
            pair=s.nll(prefix,seq)
            for i,t in enumerate(seq):
                inputs=torch.tensor([prefix+t])
                logits=s.model(input_ids=inputs).logits[0,len(prefix)-1:-1]
                nll=torch.nn.functional.cross_entropy(logits,torch.tensor(t),reduction='sum')
                self.assertAlmostEqual(pair[i].item(),nll.item(),places=3)
        for i,v in enumerate([3.4009,-1.10695]):
            self.assertAlmostEqual(scores[i],v,places=3)
            self.assertAlmostEqual(s.score([texts[0],texts[i+1]])[0],v,places=3)
