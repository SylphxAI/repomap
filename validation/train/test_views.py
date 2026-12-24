"""Synthetic, standalone contract and mechanism checks."""
import unittest

import views


def extract(query, files):
    hits = [{'path': path, 'x': {}} for path in files]
    views.augment(query, files, hits)
    return [h['x'] for h in hits]


class Views(unittest.TestCase):
    def test_contract(self):
        files = {'f': b'\xff def colour_map():\n    pass', 'not_a_hit': None}
        x = {'score_ratio': .4}
        hits = [{'path': 'f', 'x': x}, {'path': 'absent', 'x': {}}]
        self.assertIsNone(views.augment('colour map', files, hits))
        self.assertIs(x, hits[0]['x'])
        self.assertEqual(.4, x['score_ratio'])
        self.assertIsInstance(views.KEYS, tuple)
        self.assertLessEqual(len(views.KEYS), 24)
        self.assertEqual(len(set(views.KEYS)), len(views.KEYS))
        self.assertEqual(set(x), set(views.KEYS) | {'score_ratio'})
        self.assertGreater(x['v_whole'], 0.)
        self.assertFalse(any(hits[1]['x'].values()))
        for key in views.KEYS:
            self.assertIs(type(x[key]), float)
            self.assertTrue(0 <= x[key] <= 1)
        views.augment('', files, hits)
        self.assertFalse(any(x[k] for k in views.KEYS))
        views.augment('colour', files, [])

    def test_phrase_lift_and_locality(self):
        close, inverted, distant = extract('Render colour maps', {
            'a': b'renderColourMap', 'b': b'map colour render',
            'c': b'render' + b' ' * 900 + b'colour' + b' ' * 900 + b'map'})
        self.assertEqual(close['v_whole'], distant['v_whole'])
        self.assertEqual(close['v_ordered'], 1.)
        self.assertAlmostEqual(close['v_pair_lift'], 2 / 3)
        self.assertEqual(inverted['v_ordered'], 0.)
        self.assertEqual(distant['v_joint'], 0.)
        self.assertGreater(close['v_joint'], 0.)
        self.assertGreater(close['v_passage'], distant['v_passage'])
        self.assertGreater(distant['v_echo'], 0.)
        self.assertEqual(close['v_echo'], 0.)

    def test_report_and_ownership(self):
        query = ('Blank thumbnail\n`loadTile` fails\nFile "src/grid.py", line 10, in resize\n'
                 '```py\nfetch(tile)\n```')
        impl, client = extract(query, {
            'src/grid.py': b'def loadTile():\n    resize(blank_thumbnail)\n',
            'test.py': b'loadTile()\nfetch(tile)'})
        for key in ['v_title', 'v_marked', 'v_trace', 'v_frames', 'v_owner', 'v_bridge']:
            self.assertGreater(impl[key], 0., key)
        self.assertEqual(client['v_owner'], 0.)
        self.assertEqual(client['v_bridge'], 0.)
        self.assertGreater(client['v_code'], 0.)

    def test_far_from_first_snippet_and_order_invariance(self):
        files = {'one': b' ' * 32768 + b'tunnel_closed', 'two': b'tunnel'}
        query = 'tunnel\n' + 'unrelated prose\n' * 100 + 'closed'
        forward = extract(query, files)
        self.assertEqual(forward, extract(query, dict(reversed(files.items())))[::-1])
        self.assertEqual(forward[0]['v_bridge'], 1.)
        self.assertEqual(forward[1]['v_bridge'], 0.)


if __name__ == '__main__':
    unittest.main()
