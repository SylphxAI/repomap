from collections import Counter
import unittest
import numpy as np
import torch
import mosaic as m
import mosaic_eval


def hit(a, b):
    return dict(path='file', start=a, end=b)


class Highlights(unittest.TestCase):
    def test_best(self):
        z = np.arange(25, dtype='f').reshape(5, 5)
        taken = set()
        self.assertEqual(m.best(z, 2, 4, taken), (4, 4))
        self.assertEqual(m.best(z, 2, 4, taken), (3, 4))
        self.assertEqual(m.best(z, 4, 4, taken), (4, 4))
        self.assertEqual(m.best(z, 1, 6, taken), (5, 5))
        with self.assertRaises(ValueError):
            m.best(z, 6, 6, taken)

    def test_random(self):
        rng = np.random.default_rng(3745)
        for _ in range(50):
            z = rng.normal(size=(80, 16))
            a = int(rng.integers(1, 70))
            b = int(rng.integers(a + 1, 81))
            options = sorted(((s, e) for s in range(a, b + 1) for e in range(s, min(s + 16, b + 1))),
                             key=lambda r: -z[r[0] - 1, r[1] - r[0]])
            taken = set()
            for r in options[:8]:
                self.assertEqual(m.best(z, a, b, taken), r)

    def test_train_infer(self):
        text = b'start\n' * 2030 + b'needle\n' + b'repeat\n' * 128
        x = m.pack(m.encode('needle', 'file', text))
        model, stats = m.fit([(x[:42], [(1, 5)], 1), (x[2000:], [(31, 31)], 3)], epochs=1)
        self.assertEqual(stats['exposures'], 4)
        raw = [hit(2010, 2080), hit(2010, 2080), hit(2050, 2159)]
        learned, lexical = m.predict(model, 'needle', {'file': text}, raw)
        self.assertEqual(lexical[0], hit(2031, 2031))
        self.assertNotEqual(lexical[0], lexical[1])
        with torch.no_grad():
            z = model(torch.from_numpy(x)[None].float() / 127, torch.tensor([len(x)]))
            self.assertEqual(learned, m.project(raw, {'file': z[0, :, :16].numpy()}))

    def test_scores(self):
        c = Counter()
        mosaic_eval.update(c, [hit(1, 4)], [hit(2, 3)], [hit(2, 2)], {'file': [(2, 3)], 'b': []})
        self.assertEqual(c['exact_wins'], 1)
        self.assertEqual(c['vs_lexical_exact_wins'], 1)
        self.assertEqual(c['proposed_exact_multi_any'], 1)
        self.assertEqual(c['proposed_multiline_labels'], 1)
        self.assertEqual(c['lexical_overlap_any'], 1)
        with self.assertRaises(Exception):
            mosaic_eval.update(c, [hit(2, 4)], [hit(1, 3)], [hit(2, 2)], {'file': []})
