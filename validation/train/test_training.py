"""Offline collector checks using synthetic blobs; no checkout or engine."""

import tempfile
import unittest
from unittest.mock import patch

import training


class TrainingTests(unittest.TestCase):
    def test_old_ranges(self):
        with tempfile.TemporaryDirectory() as directory:
            training.git(directory, 'init', '-q', '--bare', '--template=')

            def blob(data):
                return training.git(directory, 'hash-object', '-w', '--stdin', data=data).strip()

            old = blob(b'a\nb\nc\nd\ne\n')
            edited = blob(b'A\nb\nC\ne\nextra\n')
            inserted = blob(b'first\na\nb\nc\nd\ne\nlast\n')
            self.assertEqual(training.ranges(directory, old, edited), [(1, 1), (3, 4)])
            self.assertEqual(training.ranges(directory, old, inserted), [])

    def test_first_parent_window(self):
        def record(stamp, parents):
            header = stamp + b' ' + parents + b'\x1fpath.c\0'
            return header + b'\n:100644 100644 a b M\0path.c\0:100644 100644 b c M\0test.c\0'

        valid = b'1700000000'
        raw = (record(b'1800000000', b'future') + record(valid, b'new')
               + record(valid, b'p q') + record(valid, b'old')
               + record(valid, b'boundary') + record(b'1600000000', b'past') * 745)
        with patch.object(training, 'git', return_value=raw):
            rows = list(training.history(None, None, ('.c',)))
        self.assertEqual([parent for parent, _, _ in rows], ['old', 'new'])
        self.assertEqual(rows[0][1:], ('path.c', {'path.c': (b'a', b'b'), 'test.c': (b'b', b'c')}))

    def test_group_integrity(self):
        files = {'a.c': b'a', 'b.c': b'b'}
        a, b = (b'a', b'A'), (b'b', b'B')
        rows = [
            ('base', 'a.c', {'a.c': a}),
            ('later', 'multi', {'a.c': a, 'b.c': b}),
            ('after', 'drift', {'a.c': a, 'b.c': (b'other', b'B')}),
            ('after', 'absent', {'a.c': a, 'c.c': b}),
        ] + [('next', 'single', {'b.c': b})] * 13
        with (patch.object(training, 'history', return_value=iter(rows)),
              patch.object(training, 'snapshot', return_value=(files, files)),
              patch.object(training, 'ranges', return_value=[])):
            first, second = training.groups(None, None, None)
        self.assertEqual(first[0], 'base')
        self.assertEqual(first[2][:2], [('a.c', {'a.c': []}), ('multi', {'a.c': [], 'b.c': []})])
        self.assertEqual(len(first[2]), 14)
        self.assertEqual(second, ('next', files, [('single', {'b.c': []})]))


if __name__ == '__main__':
    unittest.main()
