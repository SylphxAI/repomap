"""Synthetic byte streams and a throwaway local history."""
from math import sqrt
import unittest
from unittest.mock import Mock

import history


BASE = 'bf' * 20
MARK = b'\0C\0\0'


def change(path, modes=b'100644 100644', status=b'M'):
    old = b'0' if status == b'A' else b'a'
    new = b'0' if status == b'D' else b'b'
    return b':' + modes + b' ' + old * 40 + b' ' + new * 40 + b' ' + status + b'\0' + path + b'\0'


def commit(*paths):
    return MARK + b'\n' + b''.join(map(change, paths))


def candidates(*paths):
    return [{'path': path, 'x': {'score_ratio': .5}} for path in paths]


class TestHistory(unittest.TestCase):
    def test_real_log_stops_at_snapshot(self):
        import subprocess
        import tempfile
        from pathlib import Path
        with tempfile.TemporaryDirectory() as d:
            def git(*args):
                return subprocess.check_output(['git', '-c', 'user.name=Test',
                    '-c', 'user.email=test@example.invalid', '-c', 'core.hooksPath=/dev/null',
                    '-c', 'commit.gpgsign=false', *args], cwd=d)

            git('init', '-q', '--template=')
            for i, paths in enumerate([('x', 'C', 'y'), ('x', 'C'), ('y',)]):
                for name in paths:
                    (Path(d) / name).write_text(str(i))
                git('add', '.')
                git('commit', '-qm', 'sample')
            base = git('rev-parse', 'HEAD^').decode().strip()
            files = candidates('C', 'x', 'y')
            history.add(git, base, files)
            self.assertEqual([f['x']['h_count'] for f in files], [1, 1, 0])
            self.assertEqual(files[0]['history'], [0., .5, 0.])

    def test_exact_snapshot_and_bounded_command(self):
        git = Mock(return_value=commit(b'--all'))
        files = candidates('--all')
        self.assertIsNone(history.add(git, BASE, files))
        git.assert_called_once()
        args = git.call_args.args
        self.assertEqual(args[:2], ('--no-replace-objects', 'log'))
        self.assertEqual(args[-2:], (BASE, '--'))
        self.assertEqual([a for a in args[2:] if not a.startswith('-')], [BASE])
        self.assertTrue({'--max-count=250', '--no-merges', '--min-parents=1', '--raw', '-z',
                         '--no-renames', '--format=%x00C%x00'} <= set(args))
        self.assertNotIn('--all', args)
        self.assertEqual(files[0]['history'], [0.])
        self.assertEqual(files[0]['x'], dict(score_ratio=.5, h_count=1, h_heat=1.,
                                             h_recent=1., h_leaders=0.))

    def test_recency_and_affinity(self):
        # Fifty positions back, with both empty and unrelated intervening commits.
        log = commit(b'a') + MARK + commit(b'other') * 48 + commit(b'a', b'b')
        files = candidates('b', 'missing', 'a')
        history.add(lambda *args: log, BASE, files)
        b, missing, a = files
        self.assertEqual((a['x']['h_count'], a['x']['h_heat'], a['x']['h_recent']), (2, 1.5, 1.))
        self.assertEqual((b['x']['h_count'], b['x']['h_heat'], b['x']['h_recent']), (1, .5, .5))
        pair = .5 / sqrt(2.5 * 1.5)
        self.assertEqual(a['history'], [pair, 0., 0.])
        self.assertEqual(b['history'], [0., 0., pair])
        self.assertEqual(missing['history'], [0.] * 3)
        self.assertAlmostEqual(a['x']['h_leaders'], pair / 1.5)
        self.assertAlmostEqual(b['x']['h_leaders'], pair / 3 / (.5 + 1 / 3))

    def test_raw_paths_and_file_modes(self):
        odd = b'\n\xff\t \r\n'
        header = change(b'').split(b'\0')[0]
        data = (MARK + b'\n' + change(odd, b'000000 100755', b'A') + change(b'C') +
                change(header) + change(b'\n') + change(b'link', b'120000 120000') +
                change(b'sub', b'160000 160000') + change(b'gone', b'100644 000000', b'D') +
                change(b'type', b'120000 100644', b'T'))
        files = candidates(odd.decode('utf-8', 'surrogateescape'), 'C', header, '\n',
                           'link', 'sub', 'gone', 'type', '\n\ufffd\t \r\n')
        history.add(lambda *args: data, BASE, files)
        self.assertEqual([f['x']['h_count'] for f in files], [1] * 4 + [0] * 5)
        self.assertAlmostEqual(files[0]['history'][3], .5 / sqrt(3))

    def test_non_candidates_discount_and_bulk_cutoff(self):
        files = candidates('a', 'b')
        for n in (2, 8, 63):
            data = commit(b'a', b'b', *(str(i).encode() for i in range(n)))
            history.add(lambda *args: data, BASE, files)
            self.assertEqual(files[0]['x']['h_heat'], 1.)
            expected = 0. if n == 63 else .5 / sqrt(n + 1)
            self.assertAlmostEqual(files[0]['history'][1], expected)

    def test_empty_and_rejected_inputs(self):
        git = Mock(return_value=b'')
        for bad in ('HEAD', BASE + '\n', BASE + '^', 'x' * 40, '--all'):
            with self.assertRaises(ValueError):
                history.add(git, bad, candidates('x'))
        history.add(git, BASE, [])
        git.assert_not_called()
        files = candidates('x')
        history.add(git, BASE, files)
        self.assertEqual(files[0]['x']['h_heat'], 0.)
        for malformed in (commit(b'x')[:-1], MARK + b'junk\0', MARK + change(b'x')[:-2]):
            with self.assertRaises(ValueError):
                history.add(lambda *args: malformed, BASE, files)


if __name__ == '__main__':
    unittest.main()
