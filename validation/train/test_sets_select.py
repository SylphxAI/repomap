"""Synthetic-only differential checks for the frozen SETS decision rule."""

from itertools import combinations
import unittest

import numpy as np

from sets_select import _climb, _slate, _success, choose


def _enumerate(weights, masses):
    """Independent oracle: enumerate each edit set, then tabulate coverage by mask."""
    n = weights.shape[1]
    coverage = np.zeros(1 << n)
    inclusion = np.zeros(n)
    for k in range(1, min(n, 8) + 1):
        sets = np.array(list(combinations(range(n), k)))
        products = weights[:, sets].prod(axis=2)
        conditional = products / products.sum(axis=1, keepdims=True)
        probs = masses[:, k - 1] @ conditional
        coverage[(1 << sets).sum(axis=1)] = probs
        np.add.at(inclusion, sets, probs[:, None])
    # Sum probabilities of all submasks of each possible selection.
    for i in range(n):
        pairs = coverage.reshape(-1, 2, 1 << i)
        pairs[:, 1] += pairs[:, 0]
    return inclusion, coverage


def _mask(selected):
    return sum(1 << i for i in selected)


def _reference_climb(start, n, coverage):
    result = start.copy()
    for _ in range(8):
        score = coverage[_mask(result)]
        move = None
        for old in sorted(result[2:]):
            for new in sorted(set(range(n)) - set(result)):
                trial = result.copy()
                trial[result.index(old)] = new
                value = coverage[_mask(trial)]
                if value > score:
                    score, move = value, trial
        if move is None:
            break
        result = move
    return result


def _random(rng, n):
    logits = rng.normal(0, 1.5, (4, n))
    weights = np.exp(logits - logits.max(axis=1, keepdims=True)) if n else logits
    masses = rng.random((4, 8))
    masses[:, n:] = 0
    masses[rng.random(masses.shape) < 0.25] = 0
    return weights, masses / (masses.sum() + 2.0)


class SelectionTests(unittest.TestCase):
    def test_enumerated_random_and_short(self):
        rng = np.random.default_rng(815)
        for n in [*range(11), *([11, 12, 13, 14] * 4)]:
            with self.subTest(n=n), np.errstate(all="raise"):
                w, m = _random(rng, n)
                inclusion, coverage = _enumerate(w, m)
                native = list(range(min(n, 10)))
                order = sorted(range(2, n), key=lambda i: (-inclusion[i], i))
                marginal = native[:2] + order[:8]
                coeff, actual = _slate(w, m)
                np.testing.assert_allclose(actual, inclusion, rtol=2e-13, atol=0)
                self.assertAlmostEqual(actual.sum(), (m * np.arange(1, 9)).sum())
                ends = []
                for start in [native, marginal]:
                    end = _reference_climb(start, n, coverage)
                    if n > 10:
                        got = _climb(w, coeff, np.array(start))
                        self.assertEqual(got.tolist(), end)
                    for group in [start, end]:
                        np.testing.assert_allclose(_success(w, coeff, group),
                                                   coverage[_mask(group)], rtol=2e-13)
                    ends.append(end)
                expected = max(ends, key=lambda group: coverage[_mask(group)])
                self.assertEqual(choose(w, m), (expected, marginal))

    def test_masked_sizes_and_outside(self):
        w, _ = _random(np.random.default_rng(712), 7)
        masses = np.zeros((4, 8))
        masses[2, 6] = 0.375  # Every real file included; k > 7 is masked.
        _, inclusion = _slate(w, masses)
        np.testing.assert_allclose(inclusion, 0.375)
        self.assertEqual(choose(w, masses), (list(range(7)), list(range(7))))
        w, _ = _random(np.random.default_rng(713), 13)
        self.assertEqual(choose(w, np.zeros_like(masses)),
                         (list(range(10)), list(range(10))))

    def test_extreme_logits(self):
        # Removing the dominant file by polynomial subtraction loses the
        # degree-seven sum of the tiny weights entirely in float64.
        logits = np.tile(np.linspace(-25, -22, 13), (4, 1))
        logits[:, 0] = 25
        w = np.exp(logits - 25)
        m = np.zeros((4, 8))
        m[0, 7] = 0.875
        inclusion, coverage = _enumerate(w, m)
        coeff, actual = _slate(w, m)
        np.testing.assert_allclose(actual, inclusion, rtol=2e-13, atol=0)
        for group in [list(range(10)), list(range(1, 11))]:
            np.testing.assert_allclose(_success(w, coeff, group),
                                       coverage[_mask(group)], rtol=2e-13, atol=0)
        selected, marginal = choose(w, m)
        self.assertEqual(marginal, [0, 1, *range(12, 4, -1)])
        self.assertEqual(set(selected), set(marginal))

    def test_both_starts_can_win(self):
        # Two separated local maxima. Two additional modes boost the
        # marginals of the second group without being covered by that group.
        a, b = list(range(2, 10)), list(range(10, 18))
        w = np.full((4, 20), np.exp(-25.0))
        w[0, a] = w[1, b] = 1
        w[2, b[1:] + [18]] = w[3, b[:-1] + [19]] = 1
        m = np.zeros((4, 8))
        for first, second, winner in [(0.40, 0.32, a), (0.32, 0.40, b)]:
            m[:, 7] = [first, second, 0.14, 0.14]
            selected, marginal = choose(w, m)
            self.assertEqual(marginal[:2], [0, 1])
            self.assertEqual(set(marginal[2:]), set(b))
            self.assertEqual(selected, [0, 1] + a if winner == a else marginal)

    def test_tied_exchanges_and_native_start_preference(self):
        w = np.ones((4, 14))
        w[:, 2:5] = 0.25
        w[:, 10:] = 0.5
        m = np.zeros((4, 8))
        m[0, 0] = 0.5
        # Lowest old index is replaced first by the lowest new index.
        # Both endpoints have identical membership but different slot order.
        self.assertEqual(choose(w, m), ([0, 1, 10, 11, 12, 5, 6, 7, 8, 9],
                                       [0, 1, 5, 6, 7, 8, 9, 10, 11, 12]))
        m[:] = 1 / 32
        self.assertEqual(choose(np.ones_like(w), m),
                         (list(range(10)), list(range(10))))

    def test_full_slate(self):
        rng = np.random.default_rng(3840)
        for _ in range(100):
            w, m = _random(rng, 100)
            w.setflags(write=False)
            m.setflags(write=False)
            selected, marginal = choose(w, m)
            for result in [selected, marginal]:
                self.assertEqual(result[:2], [0, 1])
                self.assertEqual(len(result), 10)
                self.assertEqual(len(set(result)), 10)
                self.assertTrue(all(type(i) is int and 0 <= i < 100 for i in result))
            coeff, _ = _slate(w, m)
            best = _success(w, coeff, selected)
            for start in [list(range(10)), marginal]:
                self.assertGreaterEqual(best, _success(w, coeff, start))


if __name__ == "__main__":
    unittest.main()
