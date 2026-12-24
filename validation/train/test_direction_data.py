"""Synthetic edit-direction checks. No fetch, external manifests or working trees."""

import hashlib
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import Mock, patch

import direction_data as data
from issue import reports
import training


class DirectionDataTests(unittest.TestCase):
    def setUp(self):
        self.root = Path(self.enterContext(TemporaryDirectory()))
        training.git(self.root, 'init', '-q', '--bare', '--template=')

    def blob(self, content):
        return training.git(self.root, 'hash-object', '-w', '--stdin', data=content).strip()

    def test_exact_zero_context_offsets(self):
        before = self.blob(b'a\nb\nc\nd\ne\nf\ng\n')
        after = self.blob(b'first\na\nB\nC\nD\nd\nf\ng\nlast')
        self.assertEqual(data._hunks(self.root, before, after), [
            (0, 0, 0, 1), (1, 2, 2, 3), (4, 1, 6, 0), (7, 0, 8, 1)])
        empty = self.blob(b'')
        self.assertEqual(data._hunks(self.root, empty, before), [(0, 0, 0, 7)])
        self.assertEqual(data._hunks(self.root, before, empty), [(0, 7, 0, 0)])

    def test_history_exact_pairs_and_limits(self):
        a, b, c = map(self.blob, [b'a\n', b'b\n', b'b\nc\n'])
        big = self.blob(b'x' * ((1 << 20) + 1))
        files = {'f.c': (a, b)}
        rows = [
            ('base', 'privacy setting', files), ('base', 'é' * 251, files),
            ('base', 'too wide', {f'{i}.c': (a, b) for i in range(9)}),
            ('base', 'é' * 250, {**files, 'bad.c': (self.blob(b'\xff'), a),
                                 'nul.c': (a, self.blob(b'abc\0')), 'large.c': (a, big)}),
            ('next', 'extend', {'f.c': (b, c)}),
            ('last', 'full', {f'{i}.c': (a, b) for i in range(8)}),
        ]
        with patch.object(training, 'history', return_value=iter(rows)) as history:
            pairs = list(data._subjects(self.root, 'pin', ('.c',)))
        history.assert_called_once_with(self.root, 'pin', ('.c',))
        self.assertEqual(len(pairs), 10)
        self.assertEqual(pairs[:2], [
            (False, 'é' * 250, 'f.c', b'a\n', b'b\n', [(0, 1, 0, 1)]),
            (False, 'extend', 'f.c', b'b\n', b'b\nc\n', [(1, 0, 1, 1)])])

    def _replay(self, rows, samples):
        raw = b'\n'.join(json.dumps(row).encode() for row in rows)
        manifest = Mock()
        manifest.read_bytes.return_value = raw
        with (patch.object(training, 'PINS', ()),
              patch.object(reports, 'MANIFEST', manifest),
              patch.object(reports, 'MANIFEST_SHA256', hashlib.sha256(raw).hexdigest()),
              patch.object(reports, 'samples', return_value=samples)):
            yield from data.examples(self.root)

    def test_reports_use_exact_fix_and_reject_incomplete_replay(self):
        path = 'file with\nnewline.go'
        query = 'privacy ' + 'x' * 501  # approved reports do not get subject filters
        before, after = b'old\nkeep\n', b'new\nkeep\nadd\n'

        def tree(content):
            record = b'100644 blob ' + self.blob(content) + b'\t' + path.encode() + b'\0'
            return training.git(self.root, 'mktree', '-z', data=record).decode().strip()

        base, fix = tree(before), tree(after)
        row = dict(repo='r', base=base, fix=fix, sha256=reports.digest(query),
                   gold={path: [[1, 1]]})
        rows = [row] + [dict(row, repo=str(i)) for i in range(471)]
        sample = ('r', base, {path: before}, [(query, {path: [(1, 1)]})], self.root)
        for samples in ([sample], [sample, sample]):
            replay = self._replay(rows, samples)
            self.assertEqual(next(replay), (True, query, path, before, after,
                                            [(0, 1, 0, 1), (2, 0, 2, 1)]))
            with self.assertRaises(ValueError):
                next(replay)
        with self.assertRaises(ValueError):
            next(self._replay(rows[:-1], [sample]))
        row['gold'][path] = [[1, 2]]
        with self.assertRaises(ValueError):
            next(self._replay(rows, [sample]))

    def test_all_reports_and_all_labels(self):
        gold = {'one.go': [(1, 1)], 'two.go': [(1, 1)]}
        rows = [dict(repo='r', base=str(i), fix='f', sha256=reports.digest('q'), gold=gold)
                for i in range(472)]
        files = dict.fromkeys(gold, b'x')
        samples = [('r', str(i), files, [('q', gold)], self.root) for i in range(472)]
        with (patch.object(data, '_objects', return_value=[(p, b'a', b'b', 1) for p in gold]),
              patch.object(data, '_hunks', return_value=[(0, 1, 0, 1)]),
              patch.object(training, 'git', return_value=b'y')):
            self.assertEqual([p[2] for p in self._replay(rows, samples)], list(gold) * 472)
            samples[0] = ('r', '0', files, [('q', {'one.go': [(1, 1)]})], self.root)
            with self.assertRaises(ValueError):
                next(self._replay(rows, samples))


if __name__ == '__main__':
    unittest.main()
