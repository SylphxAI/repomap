"""Synthetic-only tests for the physical-line feature contract."""

import unittest

import numpy as np

from mosaic_features import FEATURES, F, encode


def col(matrix, name):
    return matrix[:, FEATURES.index(name)]


class TestMosaic(unittest.TestCase):
    def test_physical_lines(self):
        self.assertEqual(len(set(FEATURES)), F)
        self.assertLessEqual(F, 56)
        for raw, n in [(b'', 0), (b'\n', 1), (b'a', 1), (b'a\n', 1),
                       (b'a\n\n', 2), (b'\r\n\r\na\rb\v\xff', 3)]:
            x = encode('', '', raw)
            self.assertEqual(x.shape, (n, F))
            self.assertEqual(x.dtype, np.float32)
            self.assertTrue(np.all(np.abs(x) <= 1))

    def test_direction(self):
        x = encode('parse', '', b'fn parse() {\n\treturn token;\n}\n\n')
        for name in ('declaration_before', 'opens_before', 'closes_after', 'exit', 'semicolon'):
            self.assertEqual(col(x, name)[1], 1, name)
        self.assertGreater(col(x, 'indent_in')[1], 0)
        self.assertLess(col(x, 'indent_out')[1], 0)
        self.assertEqual(col(x, 'blank_after')[2], 1)
        self.assertGreater(col(x, 'context_before')[1], 0)
        self.assertEqual(col(x, 'context_after')[1], 0)
        self.assertEqual(col(x, 'last_declaration_match')[1], 1)

    def test_rarity(self):
        x = encode('rare common', '', b'common common\n  common common\nrare\ncommon\n')
        np.testing.assert_array_equal(col(x, 'unique_line'), [0, 0, 1, 1])
        np.testing.assert_allclose(col(x, 'rarity'), [1/3, 1/3, 1, 1/3])
        np.testing.assert_array_equal(col(x, 'local_novelty'), [0, 0, 1, 0])
        self.assertEqual(col(x, 'distinct_fraction')[0], .5)
        self.assertEqual(col(x, 'rarest_hit').argmax(), 2)

    def test_identifier_matching(self):
        x = encode('fix server\n`read_result` 数据', '', 'HTTPServer\nread_result(数据)\nserver_id\nnone'.encode())
        np.testing.assert_array_equal(col(x, 'subject_hit'), [1, 0, 1, 0])
        for key in ('pair', 'quoted', 'call'):
            np.testing.assert_array_equal(col(x, key), [0, 1, 0, 0])

    def test_anchors(self):
        x = encode('0 4 L1 line 3 file.py:5 #L7 999999999999', '', b'\n' * 7)
        np.testing.assert_array_equal(col(x, 'explicit_line'), [1, 0, 1, 0, 1, 0, 1])
        self.assertEqual(col(x, 'line_number')[3], 1)
        self.assertEqual(col(x, 'anchor_before')[1], 1)
        self.assertEqual(col(x, 'anchor_after')[1], 1)
        self.assertEqual(col(x, 'anchor_after')[-1], 0)
        self.assertEqual(col(x, 'anchor_before')[0], 0)

    def test_caps_and_path_independence(self):
        raw = b'a' * 512 + b'\nfoo\n'
        x = encode(' ' * 8192, 'foo', raw)
        y = encode(' ' * 8192 + 'foo', 'bar', raw.replace(b'\nfoo', b' foo' * 5000 + b'\nfoo'))
        np.testing.assert_array_equal(x, y)

    def test_bounds_and_no_row_loss(self):
        raw = b''.join(f'  let id_{i} = value({i});\n'.encode() for i in range(2048))
        x = encode('id value let 3 19', '', raw)
        self.assertEqual(x.shape, (2048, F))
        self.assertTrue(np.all(np.abs(x) <= 1))


if __name__ == '__main__':
    unittest.main()
