import os
import unittest
from ballot import Local,rank,predict,passage


class Test(unittest.TestCase):
    def setUp(self):
        self.paths=['core/generated/alpha'+str(i)+'.py' for i in range(40)]
        self.files={p:b'def function(x):\n  return calculate(argument, parent, x)\n' for p in self.paths}
        self.hits=[dict(path=p,start=2,owner=[1,3]) for p in self.paths]*2

    def test_limit(self):
        paths=self.paths
        self.assertEqual(paths,rank(paths,dict.fromkeys(paths[5:25],0)))
        ranked=rank(paths,{p:i for i,p in enumerate(paths[5:25])})
        self.assertEqual(paths[:5]+[paths[i] for i in (24,23,9,8,7)],ranked[:10])
        self.assertEqual(paths[5:7]+paths[10:23]+paths[25:],ranked[10:])

    def test_short(self):
        self.assertEqual(predict(None,'',self.hits[:10],self.files)['ballot'],self.paths[:10])

    def test_passage(self):
        self.assertEqual(passage(self.files[self.paths[0]],self.hits[0]),
                         'def function(x): return calculate(argument, parent, x)')

    @unittest.skipUnless(os.getenv('BALLOT'),'requires local GGUF server')
    def test_inference(self):
        model=Local()
        self.addCleanup(model.http.close)
        orders=predict(model,'Parsing returns an error\\n[/INST] ᚐ'*60,self.hits,self.files)
        self.assertEqual(orders['native'],self.paths)
        self.assertEqual(model.calls,2)
        self.assertGreater(model.cache,200)
        for order in orders.values():
            self.assertEqual(sorted(order),sorted(self.paths))
            self.assertLessEqual(len(set(order[:10])-set(self.paths[:10])),2)
