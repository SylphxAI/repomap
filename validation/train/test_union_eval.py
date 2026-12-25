from collections import Counter
import os
from pathlib import Path
import unittest
import intent
import union_eval as ev


class Frozen(unittest.TestCase):
    def test_scoring(self):
        c = Counter()
        ev.score(c,'ad',list('abc'),list('abcd'),list('abd'),list('abc'))
        ev.score(c,'c',list('abc'),list('abcd'),list('abd'),list('abc'))
        ev.score(c,'x',[],[],[],[])
        self.assertEqual((c['multi10'],c['vs_restricted_won'],c['vs_restricted_lost'],
                          c['outside_selected'],c['control_all10'],c['queries']),(1,1,1,2,1,3))
        for full,limited in [('bac','abc'),('abc','abd'),('abcd','abc'),('ab','abc'),
                             ('abe','abc'),('abb','abc')]:
            self.assertRaises(ValueError,ev.score,c,'a',list('abc'),list('abcd'),list(full),list(limited))

    def test_empty(self):
        self.assertEqual(ev.infer(ev.load(),None,None,'x',{'files':[]},[],[]),([],[],[]))

    @unittest.skipUnless(os.getenv('NATIVE'),'requires native capture')
    def test_replay(self):
        binary = Path(os.getenv('BINARY','target/release/repomap-features')).resolve(strict=True)
        files = {f'reader{i}.py':f'def parse_key{i}():\n    return get_reader()\n'.encode() for i in range(18)}
        qs = ['get_reader fails\nat parse_key3()\nwhen parsing a data stream','get_reader']
        model = ev.load()
        idx = ev.Index()
        idx.refresh(files)
        source = intent.build([('BUG reader',{'reader3.py','reader5.py'})])
        for q,inputs in zip(qs,ev.collect(binary,files,qs),strict=True):
            native = [f['path'] for f in inputs[0]['files']]
            self.assertGreater(len(native),10)
            paths,ten,restricted = ev.infer(model,idx,source,q,*inputs)
            ev.score(Counter(),['reader3.py'],native,paths,ten,restricted)
            self.assertEqual([x for x in ten if x in native],restricted[:len(set(ten)&set(native))])
