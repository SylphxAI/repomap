from unittest import TestCase
from itertools import product
from random import Random
import lens, budget


class TestBudget(TestCase):
    def test_exact(self):
        rng = Random(23)
        for _ in range(120):
            opts = [[(rng.randint(1,20),rng.random(),(i,j)) for j in range(4)] for i in range(4)]
            floor = sum(min(o[0] for o in group) for group in opts)
            cap = rng.randint(floor,80)
            expected = max((sum(o[1]/r for r,o in enumerate(plan,1)),[o[-1] for o in plan])
                           for plan in product(*opts) if sum(o[0] for o in plan)<=cap)[1]
            self.assertEqual(expected,budget.frontier(opts,cap))

    def test_cost(self):
        raw = [dict(path=p,start=1,end=2,owner=[1,4]) for p in ['a','b','a','c','d']]
        files = dict(a=b'1\n2\n3\nreturn 42',b=b'1\n2\n3\n4',c=b'1\n'*3000,d=b'1\n2\n3\n4')
        packed=lens.capture('return 42', files, raw)
        model=dict(coef=[15]+[0]*40,singleton=.7)
        res=budget.predict(model,packed,raw,raw)
        self.assertEqual([h['path'] for h in res],['a','b','a','c','d'])
        self.assertEqual(len({tuple(h.values()) for h in res}),5)
        self.assertIn(dict(path='a',start=4,end=4),res)
        self.assertEqual(res[3],dict(path='c',start=1,end=2))
        self.assertLessEqual(sum(h['end']-h['start']+1 for h in res),10)
        self.assertEqual(budget.predict(model,[],[],[]),[])
