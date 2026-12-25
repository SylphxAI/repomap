import os
import unittest
from pathlib import Path
import torch
import numpy as np

import intent
import footprint_eval as ev


class Frozen(unittest.TestCase):
    def test_empty(self):
        self.assertEqual(ev.infer(ev.load(),None,None,None,None,'x',{'files':[]}),([],[]))

    @unittest.skipUnless(os.getenv('NATIVE'),'requires native capture')
    def test_replay(self):
        binary = Path(os.getenv('BINARY','target/release/repomap-features')).resolve(strict=True)
        files = {f'reader{i}.py':f'def parse_key{i}():\n    return get_reader()\n'.encode() for i in range(18)}
        qs = ['get_reader fails\nat parse_key3()\nwhen parsing a data stream','get_reader']
        model = ev.load()
        idx = ev.Index()
        idx.refresh(files)
        source = intent.build([('BUG reader',{'reader3.py','reader5.py'})])
        changes = [{'reader3.py':{b'def parse_key3():'},'reader5.py':{b'return get_reader()'}}]
        rows = ev.capture(binary,files,[(q,{}) for q in qs],paths_only=True)
        for q,row in zip(qs,rows,strict=True):
            paths,ten = ev.infer(model,idx,source,changes,files,q,row)
            self.assertGreater(len(paths),10)
            x,m,z = ev.align(idx,source,q,row['files'],row['pairs'][0])
            p = ev.design(changes,q,files,paths,{})
            self.assertGreater(p[0].sum(),0)
            v = torch.ones((1,len(paths)),dtype=torch.bool)
            with torch.no_grad():
                scores = model(*(torch.from_numpy(a[None]) for a in (x,m,z)),v,torch.from_numpy(p[None]))
            self.assertEqual(ten,[paths[i] for i in ev.lf.order(scores,v).flatten().tolist()])
            self.assertTrue(np.isfinite(scores.numpy()).all())
