import os
import unittest
from collections import Counter
from pathlib import Path
import torch
import numpy as np

import intent
import perturb_data as train
import perturb_eval as ev


class Frozen(unittest.TestCase):
    def test_scoring(self):
        c = Counter()
        paths = list('abcdefghijklmn')
        ten = list('abcdefghim')
        ev.score(c,'am',paths,ten)
        ev.score(c,'j',paths,ten)
        ev.score(c,'x',[],[])
        self.assertEqual((c['multi_won'],c['won'],c['lost'],c['pool']),(1,1,1,2))
        self.assertRaises(ValueError,ev.score,c,'a',paths,ten[::-1])
        self.assertRaises(ValueError,ev.score,c,'a',paths,ten[:-1])
        self.assertRaises(ValueError,ev.score,c,'a',paths,ten[:-1]+['a'])

    @unittest.skipUnless(os.getenv('NATIVE'),'requires native capture')
    def test_replay(self):
        binary = Path(os.getenv('BINARY','target/release/repomap-features')).resolve(strict=True)
        files = {f'reader{i}.py':f'def parse_key{i}():\n    return get_reader()\n'.encode() for i in range(18)}
        qs = ['get_reader fails\nat parse_key3()\nwhen parsing a data stream','get_reader']
        model = ev.load()
        idx = ev.Index()
        idx.refresh(files)
        source = intent.build([('BUG reader',{'reader3.py','reader5.py'})])
        for q,(paths,row,probes) in zip(qs,ev.collect(binary,files,qs),strict=True):
            slate,views = train.collect(binary,files,q)
            self.assertEqual((slate,views),(row['files'],probes))
            self.assertGreater(len(paths),10)
            ten = ev.infer(model,idx,source,q,paths,row,probes)
            x,m,z = ev.align(idx,source,q,slate,row['pairs'][0])
            p = train.design(paths,views)
            v = torch.ones((1,len(paths)),dtype=torch.bool)
            with torch.no_grad():
                scores = model(*(torch.from_numpy(a[None]) for a in (x,m,z)),v,torch.from_numpy(p[None]))
            self.assertEqual(ten,[paths[i] for i in ev.lf.order(scores,v).flatten().tolist()])
            self.assertTrue(np.isfinite(scores.numpy()).all())
