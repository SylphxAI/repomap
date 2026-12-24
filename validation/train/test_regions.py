"""Synthetic-only checks of the offline region estimator."""

import json
import unittest

import regions


def hit(path, start, end):
    return dict(path=path, start=start, end=end)


def fixture(index, paths=('a',), n=24):
    lines = [b'    value = fallback()'] * n
    lines[index-1] = b'    value = chooseWindow()'
    files = {path: b'\r\n'.join(lines) for path in paths}
    return regions.capture('choose_window fails\n\n`chooseWindow`', files,
                           {'raw': [hit(path, 1, n) for path in paths]})


class RawOnly(dict):
    def __getitem__(self, k):
        if k != 'raw':
            raise AssertionError('not a raw hit')
        return super().__getitem__(k)


class Regions(unittest.TestCase):
    def setUp(self):
        self.model = regions.fit([(fixture(i), {'a': [[i, i]]}) for i in range(1, 21)])

    def test_isolation_and_frozen_prediction(self):
        src = b'// example\nif need {\n  demo()\n}\n'
        raw = [hit('file', 1, 4)]
        a = regions.capture('demo', {'file': src}, RawOnly(raw=raw, gold=object()))
        b = regions.capture('demo', {'file': src, 'other': None}, {'raw': raw})
        self.assertEqual(a, b)
        self.assertNotIn('demo', json.dumps(a))
        before = json.dumps([a, self.model], allow_nan=False)
        self.assertEqual(regions.predict(self.model, a), regions.predict(self.model, b))
        self.assertEqual(before, json.dumps([a, self.model]))

    def test_relocated_signal_multi_file(self):
        paths = list('bdcefagjih')
        features = fixture(71, paths, 84)
        predicted = regions.predict(self.model, features)
        self.assertEqual(predicted, [hit(path, 71, 71) for path in paths])

    def test_restore_with_last_slot(self):
        paths = list('abcdefghi')
        got = regions.predict(self.model, fixture(7, paths))
        self.assertEqual(got, [hit(p, 7, 7) for p in paths] + [hit('a', 1, 24)])

    def test_nested_and_free_budget(self):
        features = fixture(6)
        features += [['a', 6, 6, ''], ['b', 1, 1, ''], ['a', 6, 6, '']]
        results = regions.predict(self.model, features)
        self.assertEqual(list(dict.fromkeys(r['path'] for r in results)), ['a', 'b'])
        self.assertIn(hit('a', 6, 6), results)
        self.assertIn(hit('b', 1, 1), results)
        self.assertEqual(len(results), 10)
        self.assertEqual(len({tuple(r.values()) for r in results}), 10)

    def test_fallbacks(self):
        raw = [hit('a', 1, 2), hit('a', 5, 5), hit('absent', 1, 2)]
        f = regions.capture('', {'a': b'a\n\xff\n'}, {'raw': raw})
        for gold in [{}, {'a': []}, {'other': [(1, 2)]}, {'a': [(3, 5)]}]:
            model = regions.fit([(f, gold)])
            self.assertEqual(regions.predict(model, f), raw[:1])
        self.assertEqual(regions.predict(regions.fit([]), []), [])

    def test_offset_and_inclusive_overlap(self):
        f = regions.capture('needle', {'p': b'\n'*9 + b'needle\nxyz\n'},
                            {'raw': [hit('p', 10, 11)]})
        model = regions.fit([(f, {'p': [[7, 10], [11, 13]]})])
        self.assertTrue(model['coef'])
        self.assertLess(model['singleton'], .5)
        for r in regions.predict(model, f):
            self.assertTrue(10 <= r['start'] <= r['end'] <= 11)

    def test_uncertain_long_hits_keep_coverage(self):
        paths = list('abcdefghij')
        f = regions.capture('missing', dict.fromkeys(paths, b'ab();\n'*100),
                            {'raw': [hit(p, 1, 100) for p in paths]})
        self.assertEqual(regions.predict(self.model, f), [hit(p, 1, 100) for p in paths])

    def test_size_and_oversized_raw(self):
        n = regions._LIMIT
        f = regions.capture('word', {'p': b'abc\n'*(n+1)},
                            {'raw': [hit('p', 1, n)]*10})
        self.assertLess(len(json.dumps(f)), 1 << 20)
        raw = [hit('p', 1, n+1)]
        f = regions.capture('word', {'p': b'abc\n'*(n+1)}, {'raw': raw})
        self.assertEqual(regions.predict(self.model, f), raw)


if __name__ == '__main__':
    unittest.main()
