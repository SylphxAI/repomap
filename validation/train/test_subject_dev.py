"""Synthetic collector tests only; no external data, network, Git or search."""

import unittest
from unittest.mock import patch

import subject_dev as dev
import training


SUBJECT = 'Fix path normalization for mixed separators'
FILES = {f'src/{i}.c': b'x' for i in range(78)} | {'main.c': b'a', 'test.c': b'b'}


class SubjectDevTests(unittest.TestCase):
    def test_owner_isolation(self):
        dev.check_pins()
        self.assertGreaterEqual(len(dev.PINS), 10)
        pin = 'a' * 40
        for owner in ('LEAFLET', 'Jhy', 'nLoG', 'TOX-dev', 'LIBUV'):
            with self.subTest(owner=owner), patch.object(
                    dev, 'PINS', dev.PINS + ((owner + '/other', pin, 'c'),)):
                with self.assertRaises(ValueError):
                    dev.check_pins()

    def test_subject_rules(self):
        self.assertTrue(dev.meaningful(SUBJECT))
        self.assertTrue(dev.meaningful('Add tests for recursive directory creation rules'))
        for q in ('Fix bug', 'Fix the tests and add more tests', 'Normalize mixed separators',
                  SUBJECT + '!' * 100, ' -' + SUBJECT, SUBJECT + '\n', SUBJECT + '\0',
                  SUBJECT + ' in normalize.C', 'Revert ' + SUBJECT, SUBJECT + ' for CVE-1234',
                  SUBJECT + ' from https://example.invalid', SUBJECT + ' for credentials',
                  SUBJECT + ' in 123456789abc', 'chore: ' + SUBJECT):
            with self.subTest(q=q):
                self.assertFalse(dev.meaningful(q))

    def test_all_modified_sources_and_no_drift(self):
        main, test = (b'a', b'A'), (b'b', b'B')
        rows = [
            ('base', SUBJECT, {'main.c': main, 'test.c': test}),
            ('later', 'Handle missing input directory name', {'test.c': test}),
            ('drift', 'Detect mixed path separators in nested directories',
             {'main.c': main, 'test.c': (b'other', b'B')}),
        ]
        with (patch.object(training, 'history', return_value=iter(rows)),
              patch.object(training, 'snapshot', return_value=(FILES, FILES)),
              patch.object(training, 'ranges', side_effect=[[(1, 1)], [], []])):
            only, = dev.groups(None, None, ('.c',))
        self.assertEqual(only, ('base', FILES, [
            (SUBJECT, {'main.c': [(1, 1)], 'test.c': []}), (rows[1][1], {'test.c': []})]))

    def test_order_deduplication_and_cap(self):
        gold = {'main.c': []}
        cases = [(SUBJECT + f' case {i}', gold) for i in range(45)]
        windows = [('small', {'main.c': b'a'}, cases[:2]),
                   ('first', FILES, [(SUBJECT + ' (#15)', gold)]),
                   ('empty', FILES, [(SUBJECT.upper() + '  #16', gold), ('fix', gold)])]
        windows.extend((str(i), FILES, cases[i:i + 15]) for i in range(0, 45, 15))
        with patch.object(training, 'groups', return_value=windows):
            selected = list(dev.groups(None, None, None))
        self.assertEqual([base for base, _, _ in selected], ['first', '0', '15', '30'])
        self.assertEqual([row for _, _, rows in selected for row in rows], windows[1][2] + cases[:39])

    def test_unsafe_path_and_incomplete_replay_fail(self):
        files = FILES | {'src/../file.c': b'bad'}
        with patch.object(training, 'groups', return_value=[('base', files, [])]):
            with self.assertRaises(ValueError):
                list(dev.groups(None, None, None))
        with patch.object(dev, 'samples', return_value=[]):
            with self.assertRaises(ValueError):
                dev.verify(None)
