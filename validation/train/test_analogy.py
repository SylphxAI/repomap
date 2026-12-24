import unittest
import analogy


DONOR = b'''def write_json(rows,config):
    out = begin(config)
    out.timestamp(config.timezone)
    for row in rows:
        out.append(row)
    return out.close()
'''


class TestAnalogy(unittest.TestCase):
    def test_substitute(self):
        corpus = {'donor':DONOR,'csv':DONOR.replace(b'json',b'csv').replace(b'config.timezone',b'None')}
        model=analogy.build(corpus)
        seen=analogy.predict(model,'CSV missing timezone',['donor'])
        self.assertEqual(seen[0],('csv',3,3))
        self.assertEqual(analogy.predict(model,'absent',['donor']),[])
        self.assertEqual(analogy.predict(model,'CSV missing timezone',['csv']),[])
        self.assertEqual(analogy.select(['donor'],seen),(['donor','csv'],['csv']))

    def test_insert(self):
        corpus={'one':DONOR,'two':DONOR.replace(b'    out.timestamp(config.timezone)\n',b'')}
        self.assertEqual(analogy.predict(analogy.build(corpus),'timezone',['one']),[('two',0,0)])

    def test_noop(self):
        files={'a':DONOR,'b':DONOR}
        self.assertEqual(analogy.predict(analogy.build(files),'timezone',['a']),[])
        self.assertEqual(analogy.predict(analogy.build({}),'timezone',[]),[])
        paths=list('abcdefghijk')
        self.assertEqual(analogy.select(paths,[('j',4,4),('k',3,3)])[0],paths[:10])
        self.assertEqual(analogy.select(paths,[('k',3,3)])[0],paths[:9]+['k'])
