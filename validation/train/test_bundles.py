from collections import Counter
from unittest import TestCase

import bundles
from bundles_eval import tally


class Bundles(TestCase):
    base = list('abcdefghijklmnop')

    def test_exact_budget(self):
        c = Counter()
        history = [('',set('axy'))]*10 + [('',set('acx'))] + [('',set('ypq'))]*2
        events = bundles.hypotheses(self.base,bundles.assemble(history,{'c'}))
        self.assertEqual(set(events),{frozenset('axy'),frozenset('ax')})
        pred,offers = bundles.predict(self.base,events)
        self.assertEqual(pred,list('abcdefghxy'))
        tally(c,set('axy'),self.base,pred,offers,events)
        for key in ['wins','echo','strict_echo','offered','whole']:
            self.assertEqual(c[key],1)
        tally(c,set('jxy'),self.base,pred,offers,events)
        self.assertEqual(c['echo'],2)
        self.assertEqual(c['strict_echo'],1)
        self.assertEqual(c['whole'],1)

    def test_correlated_or_not_at_all(self):
        # Same marginal proposals, but cannot take four. Marginal ranking
        # would take three; whole-set utility will not take a partial set.
        event = {frozenset('axyzw'):1}
        self.assertEqual(bundles.predict(self.base,event)[0],self.base[:10])
        self.assertEqual(bundles.predict(self.base,{}),(self.base[:10],[]))
        self.assertEqual(bundles.predict([],{}),([],[]))
        self.assertEqual(bundles.predict(self.base[:4],event)[0],self.base[:4])
