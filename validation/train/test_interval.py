"""Synthetic checks; no corpus, native binary or saved model required."""
import json
import unittest

import interval
import lens


def hit(path, a, b):
    return dict(path=path, start=a, end=b)


def sample(k, width):
    lines = ['    value = foo()'] * 20
    lines[k:k+width] = (['    if expired(token):', '        return renew(token)']
                        if width == 2 else ['    renew(token)'])
    raw = [hit('a', 1, len(lines))]
    packed = lens.capture('expired token', {'a': '\n'.join(lines).encode()}, raw)
    return dict(features=packed, raw=raw, pool=raw, gold={'a': [(k+1, k+width)]})


def cost(hits):
    return sum(h['end']-h['start']+1 for h in hits)


class IntervalTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.model = interval.fit([sample(k, w) for k in range(1, 11) for w in (1, 2)])

    def test_exact_and_replay(self):
        replay = json.loads(json.dumps(self.model, allow_nan=False))
        for w in (1, 2):
            r = sample(13, w)
            args = r['features'], r['raw'], r['pool']
            expected = [hit('a', 14, 13+w)]
            self.assertEqual(interval.predict(self.model, *args), expected)
            self.assertEqual(interval.predict(replay, *args), expected)
            choices = interval.candidates(replay, *args)
            self.assertTrue({('a', 13, 14), ('a', 14, 15), ('a', 14, 14),
                             ('a', 1, 20)} <= choices)

    def test_affordability_and_slots(self):
        raw = [hit('b', 1, 2), hit('a', 1, 9), hit('c', 1, 20), hit('a', 10, 10)]
        pool = [dict(hit('b', 2, 2), owner=[2, 11]), hit('b', 1, 11),
                dict(hit('a', 1, 2), owner=[0, 9]), hit('x', 1, 5)]
        packed = lens.capture('test', dict(a=b'test\n'*20, b=b'other\n'*12),
                              [h for h in raw if h['path'] != 'c'])
        choices = interval.candidates(self.model, packed, raw, pool)
        self.assertIn(('b', 2, 11), choices)  # Can borrow 8 lines from a.
        self.assertNotIn(('b', 1, 11), choices)  # Cannot borrow from missing c.
        self.assertIn(('a', 1, 9), choices)
        self.assertEqual({s for s in choices if s[0] not in 'ab'}, {('c', 1, 20)})
        self.assertTrue(all(1 <= a <= b <= {'a': 20, 'b': 12, 'c': 20}[f]
                            for f, a, b in choices))
        out = interval.predict(self.model, packed, raw, pool)
        self.assertEqual([h['path'] for h in out], ['b', 'a', 'c', 'a'])
        self.assertEqual(out[2], raw[2])
        self.assertLessEqual(cost(out), cost(raw))
        spans = {(h['path'], h['start'], h['end']) for h in out}
        self.assertEqual(len(spans), len(raw))
        self.assertTrue(spans <= choices)

    def test_tight_and_empty(self):
        r = sample(3, 2)
        raw = [hit('a', i, i) for i in range(1, 11)]
        args = r['features'], raw, r['pool']
        self.assertTrue(all(a == b for _, a, b in interval.candidates(self.model, *args)))
        self.assertEqual(cost(interval.predict(self.model, *args)), 10)
        empty = interval.fit([dict(r, gold={'a': []})])
        self.assertEqual(interval.predict(empty, *args), raw)
        self.assertEqual(interval.predict(self.model, [], [], []), [])
        self.assertEqual(interval.candidates(self.model, [], [], []), set())


if __name__ == '__main__':
    unittest.main()
