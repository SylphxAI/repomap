"""Synthetic only. Run with python3 -m unittest."""

import unittest

from focus import _learned, render


MODEL = {'signed_log1p': {'f': 1.0}, 'log_width': -1.0, 'reciprocal_rank': 1.0}


def row(*entries):
    return {'raw': [], 'positions': [], 'files': [
        {'path': path, 'x': {}, 'lines': [
            {'start': a, 'end': b, 'x': {'f': f}} for a, b, f in spans
        ]} for path, spans in entries
    ]}


class FocusTests(unittest.TestCase):
    def test_prior_signed_log_and_inclusive_width(self):
        r = row(('a', [(1, 1, 0), (2, 2, 0), (3, 5, 1), (6, 6, -2)]),
                ('b', [(1, 1, 0), (2, 2, 5)]))
        self.assertEqual(_learned(r, MODEL), [
            ('b', 2, 2), ('a', 1, 1), ('a', 2, 2), ('b', 1, 1),
            ('a', 3, 5), ('a', 6, 6)])

    def test_stable_top_ten(self):
        r = row(('a', [(i, i, 0) for i in range(12, 0, -1)]))
        model = dict(MODEL, reciprocal_rank=0)
        self.assertEqual(_learned(r, model), [('a', i, i) for i in range(12, 2, -1)])

    def test_merged_source_order_crlf(self):
        r = row(('x', [(3, 4, 10), (1, 3, 2)]))
        text, visible = render(r, {'x': 'top\r\n  abc\r\n\r\nxyz\r\nend\r\n'}, MODEL)
        self.assertEqual(text, '\nx\nFocus: 3-4, 1-3\n1: top\n2:   abc\n3: \n4: xyz\n5: end\n')
        self.assertEqual(visible, {('x', i) for i in range(1, 6)})

    def test_utf8_exact_fit_and_neighbors(self):
        r = row(('雪', [(2, 2, 0)]))
        files = {'雪': 'α\n🐚\nω'}
        fragment = '\n雪\n2: 🐚\n'
        size = len(fragment.encode())
        self.assertEqual(render(r, files, MODEL, size - 1), ('', set()))
        self.assertEqual(render(r, files, MODEL, size), (fragment, {('雪', 2)}))
        self.assertEqual(render(r, files, MODEL)[1], {('雪', i) for i in range(1, 4)})

    def test_caps_and_visible_roundtrip(self):
        files = {'📄.a': 'α\nb\n\nd\n雪\nf\ng', 'b': '界\ny\nz'}
        r = row(('📄.a', [(5, 6, 3), (2, 2, 2)]), ('b', [(1, 1, 0)]))
        for cap in range(160):
            text, visible = render(r, files, MODEL, cap)
            self.assertLessEqual(len(text.encode()), cap)
            seen = set()
            for line in text.split('\n'):
                if line in files:
                    path = line
                elif line and not line.startswith('Focus: '):
                    n, content = line.split(': ', 1)
                    self.assertEqual(content, files[path].split('\n')[int(n) - 1])
                    self.assertNotIn((path, int(n)), seen)
                    seen.add((path, int(n)))
            self.assertEqual(visible, seen)

    def test_oversize_and_missing(self):
        r = row(('missing', [(1, 1, 0)]), ('a', [(1, 2, 0)]), ('b', [(8, 8, 0)]))
        files = {'a': 'x' * 3000 + '\nsmall', 'b': 'short'}
        self.assertEqual(render(r, files, MODEL)[1], {('a', 2)})
        self.assertEqual(render(row(), files, MODEL), ('', set()))

    def test_center_not_file_prefix(self):
        r = row(('a', [(501, 501, 0)]))
        text, visible = render(r, {'a': '123456789\n' * 1000}, MODEL)
        self.assertLessEqual(len(text.encode()), 2800)
        self.assertIn('Focus: 501\n', text)
        self.assertTrue({('a', i) for i in [500, 501, 502]} <= visible)
        self.assertNotIn(('a', 1), visible)
