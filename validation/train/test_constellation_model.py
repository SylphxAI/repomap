"""Synthetic, CPU-only checks of the companion slate scorer."""

import unittest

import numpy as np
import torch

from constellation_model import _listwise_loss, fit


def _slates():
    # Reuse the producer's storage and vary both the size and positive count.
    rng = np.random.default_rng(42)
    x = np.empty((64, 5), np.float32)
    y = np.empty(64, bool)
    for i in range(513):  # multiple batches and a short last batch
        n = 2 + i % 63
        x[:n] = rng.normal(size=(n, 5))
        x[:n, -1] = 4
        y[:n] = False
        y[rng.permutation(n)[:1 + i % (n - 1)]] = True
        x[:n, 0] = np.where(y[:n], 1, -1)
        yield x[:n], y[:n]
        x.fill(np.nan)
        y.fill(False)


class ConstellationTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.model = fit(_slates())

    def test_loss_weights_every_slate_equally(self):
        # Softmax masses (1/4, 3/4) and (1/6, 2/6, 3/6); the second
        # slate puts half of its target mass on each of rows 0 and 2.
        scores = torch.tensor([1., 3., 1., 2., 3.]).log().requires_grad_()
        valid = torch.tensor([[True, True, False], [True, True, True]])
        positives = torch.tensor([[False, True, False], [True, False, True]])
        loss = _listwise_loss(scores, positives, valid)
        expected = -(np.log(3/4) + (np.log(1/6) + np.log(3/6)) / 2) / 2
        self.assertAlmostEqual(loss.item(), expected, places=6)
        loss.backward()
        np.testing.assert_allclose(scores.grad.numpy(), [1/8, -1/8, -1/6, 1/6, 0], atol=1e-7)

    def test_learns_affinity_from_labels(self):
        # Same features and seed: reversing supervision should reverse the rank.
        reversed_model = fit((x, ~y) for x, y in _slates())
        x = np.zeros((2, 5), np.float32)
        x[:, 0] = [-1, 1]
        x[:, -1] = 4
        scores = self.model.logits(x)
        reversed_scores = reversed_model.logits(x)
        self.assertGreater(scores[1], scores[0])
        self.assertLess(reversed_scores[1], reversed_scores[0])
        self.assertNotEqual(self.model.digest(), reversed_model.digest())

    def test_exact_row_independence(self):
        x = np.random.default_rng(7).normal(size=(71, 5)).astype(np.float32)
        x[:, -1] = 4
        scores = self.model.logits(x)
        self.assertEqual(scores.shape, (71,))
        self.assertEqual(scores.dtype, np.float32)
        self.assertTrue(np.isfinite(scores).all())
        np.testing.assert_array_equal(self.model.logits(x[::-1]), scores[::-1])
        for i in (0, 27, 70):
            np.testing.assert_array_equal(self.model.logits(x[i:i+1]), scores[i:i+1])

    def test_repeatable_state_and_no_torch_global_changes(self):
        state = torch.get_rng_state()
        threads = torch.get_num_threads()
        repeated = fit(_slates())
        self.assertTrue(torch.equal(state, torch.get_rng_state()))
        self.assertEqual(torch.get_num_threads(), threads)
        self.assertRegex(self.model.digest(), r"^[0-9a-f]{64}$")
        self.assertEqual(self.model.digest(), repeated.digest())
        x, _ = next(_slates())
        np.testing.assert_array_equal(self.model.logits(x), repeated.logits(x))

    def test_finite_extremes_and_all_positive_slate(self):
        limit = np.finfo(np.float32).max
        x = np.array([[-limit, limit], [limit, limit]], np.float32)
        y = np.ones(2, bool)
        original = x.copy()
        model = fit(iter([(x, y)]))
        np.testing.assert_array_equal(x, original)
        self.assertTrue(np.isfinite(model.logits(-x)).all())
        # Flipping the constant column changes the scaler, not training inputs.
        x[:, 1] = -limit
        self.assertNotEqual(model.digest(), fit(iter([(x, y)])).digest())

    def test_input_contract(self):
        x = np.ones((2, 5), np.float32)
        y = np.array([True, False])
        for invalid in ([], [(x[:1], y[:1])], [(x, y[:1])], [(x, y & False)],
                        [(x, y), (x[:, :1], y)], [(x * np.nan, y)],
                        [(np.ones((65, 5), np.float32), np.ones(65, bool))]):
            with self.assertRaises(ValueError):
                fit(iter(invalid))
        for invalid in (x[:, :1], x[0], x * np.inf):
            with self.assertRaises(ValueError):
                self.model.logits(invalid)


if __name__ == "__main__":
    unittest.main()
