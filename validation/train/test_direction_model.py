"""Synthetic CPU checks for the matched ranking and directional fits."""

import unittest

import numpy as np
import torch

from direction_model import fit


class DirectionTests(unittest.TestCase):
    queries = [[1], [2]]
    before = [[3, 4], [3, 4]]
    after = [[3, 5], [3, 6]]
    negatives = [[i] for i in range(7, 13)]

    @classmethod
    def pairs(cls, after):
        # Both queries have identical ranking targets. Only the edit identifies
        # which query should have the larger before-minus-after gap.
        return [
            (q, b, a, cls.negatives)
            for q, b, a in zip(cls.queries, cls.before, after)
        ] * 128

    @classmethod
    def setUpClass(cls):
        cls.ranking = fit(cls.pairs(cls.after), directional=False)
        cls.directional = fit(cls.pairs(cls.after), directional=True)

    def test_edit_direction(self):
        def differences(model):
            q = model.encode_query(self.queries)
            change = model.encode_code(self.before) - model.encode_code(self.after)
            return np.sum((q - q[::-1]) * change, axis=1)

        learned = differences(self.directional)
        self.assertTrue(np.all(learned > 0.1))
        self.assertTrue(np.all(learned > differences(self.ranking) + 0.1))

    def test_rank_and_encoding(self):
        bags = self.queries + self.before + [[0, 0, 65535]]
        for model in (self.ranking, self.directional):
            for encode in (model.encode_query, model.encode_code):
                vectors = encode(bags)
                self.assertEqual(vectors.shape, (len(bags), 48))
                self.assertEqual(vectors.dtype, np.float32)
                np.testing.assert_allclose(np.linalg.norm(vectors, axis=1), 1, atol=1e-6)
                self.assertEqual(encode([]).shape, (0, 48))
            q = model.encode_query(self.queries)
            scores = q @ model.encode_code(self.before[:1] + self.negatives).T
            self.assertTrue(np.all(scores[:, :1] > scores[:, 1:]))
            self.assertFalse(np.array_equal(q, model.encode_code(self.queries)))
            # Unseen hashes retain the shared initialization.
            np.testing.assert_array_equal(model.encode_query(bags)[-1], model.encode_code(bags)[-1])

    def test_determinism_and_after_isolation(self):
        bags = self.queries + self.before + self.after + self.negatives
        state = torch.get_rng_state()
        for model, repeated in (
            (self.ranking, fit(self.pairs(self.after[::-1]), directional=False)),
            (self.directional, fit(self.pairs(self.after), directional=True)),
        ):
            np.testing.assert_array_equal(model.encode_query(bags), repeated.encode_query(bags))
            np.testing.assert_array_equal(model.encode_code(bags), repeated.encode_code(bags))
        self.assertTrue(torch.equal(state, torch.get_rng_state()))


if __name__ == "__main__":
    unittest.main()
