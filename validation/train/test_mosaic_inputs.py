"""Offline synthetic bare-Git tests for the per-file training stream."""

from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

import constellation_pins
import mosaic_inputs as sampler
import test_constellation_inputs as fixtures
import training


class MosaicTests(unittest.TestCase):
    # Reuse the bare object builder, without inheriting the snapshot tests.
    setUp = fixtures.ConstellationTests.setUp
    commit = fixtures.ConstellationTests.commit

    def files(self, pin):
        return list(sampler._files(self.directory, pin, (b'.c',)))

    def test_exact_parent_at_merge_and_opaque_paths(self):
        odd = '\n:odd\t.c'
        source = {'a.c': b'a', odd: b'b', 'a.h': b'h', 'gone.c': b'g', 'type.c': b'x',
                  'link.c': ('120000', b'a.c'), 'mode.c': b'm'}
        root = self.commit('root', source)
        left = self.commit('left', {**source, 'a.c': b'changed'}, root)
        right = self.commit('right', {**source, 'a.c': b'final', odd: b'new'}, root)
        merge = self.commit('merge result', {'a.c': b'final', odd: b'new', 'a.h': b'H',
                            'added.c': b'g', 'type.c': ('120000', b'a.c'),
                            'link.c': ('120000', b'mode.c'), 'mode.c': ('100755', b'm')}, left, right)
        one = ((1, 1),)
        self.assertEqual(self.files(merge), [('left', 'a.c', b'a', one),
                                            ('merge result', odd, b'b', one),
                                            ('merge result', 'a.c', b'changed', one)])

    def test_hunks_and_independent_skips(self):
        old = b'a\nb\nc\nd\ne\n'
        boundary = b'a\n' * 2047 + b'b'
        data = {'a.c': old, 'b.c': b'b', 'empty.c': b'', 'insert.c': old, 'newbin.c': old,
                'oldbin.c': b'a\0', 'long.c': boundary + b'\nc', 'limit.c': boundary,
                'large.c': b'a' * (sampler._MAX_BYTES + 1)}
        root = self.commit('root', data)
        after = dict.fromkeys(data, b'new')
        after.update({'a.c': b'first\nA\nb\ne\nlast\n', 'insert.c': b'x\n' + old,
                      'newbin.c': b'x\0', 'limit.c': b'a\n' * 2047, 'b.c': b''})
        pin = self.commit('topic', after, root)
        self.assertEqual(self.files(pin), [('topic', 'a.c', old, ((1, 1), (3, 4))),
                                           ('topic', 'b.c', b'b', ((1, 1),)),
                                           ('topic', 'limit.c', boundary, ((2048, 2048),))])

    def test_subjects_and_commit_size_before_skips(self):
        data = {f'{i}.c': b'old' for i in range(11)}
        parent = self.commit('root', data)
        for i, subject in enumerate(['', 'fix security', 'remove credential', 'name@example.invalid',
                                     '-option', 'oversized', 'valid']):
            width = {'oversized': 11, 'valid': 10}.get(subject, 1)
            data.update({p: str(i).encode() for p in list(data)[:width]})
            parent = self.commit(subject, data, parent)
        self.assertEqual(self.files(parent), [('valid', f'{i}.c', b'5', ((1, 1),)) for i in range(10)])

    def test_paged_window_counts_ineligible_edges(self):
        pin = self.commit('root', {'a.c': b'zero'})
        for i, title in enumerate(['outside', 'first', 'security', 'unchanged', 'final']):
            pin = self.commit(title, {'a.c': str(2 if i == 3 else i).encode()}, pin)
        with patch.object(sampler, '_LIMIT', 4), patch.object(sampler, '_PAGE', 2):
            self.assertEqual(self.files(pin), [('first', 'a.c', b'0', ((1, 1),)),
                                               ('final', 'a.c', b'2', ((1, 1),))])

    def test_public_pins_limit_and_cleanup(self):
        self.assertEqual(sampler.PINS, training.PINS + constellation_pins.PINS)
        self.assertEqual(len(sampler.PINS), 27)
        row = ('topic', 'a.c', b'old', ((1, 1),))
        with (TemporaryDirectory() as cache, patch.object(training, 'git') as git,
              patch.object(sampler, '_files', return_value=[row] * 3),
              patch.object(sampler, '_MAX_FILES', 2)):
            stream = sampler.samples(Path(cache), sampler.PINS[:2])
            repo, pin, _ = sampler.PINS[0]
            self.assertEqual(next(stream), (repo, *row))
            directory = git.call_args.args[0]
            self.assertEqual(git.call_args.args[1:], ('fetch', '-q', '--depth=6501', '--no-tags',
                             '--no-recurse-submodules', '--no-auto-maintenance',
                             f'https://github.com/{repo}.git', pin))
            self.assertEqual(next(stream), (repo, *row))
            self.assertEqual(next(stream), (sampler.PINS[1][0], *row))
            self.assertFalse(Path(directory).exists())
            stream.close()
            self.assertEqual(list(Path(cache).iterdir()), [])
            with self.assertRaises(ValueError):
                list(sampler.samples(Path(cache), sampler.PINS[:1] * 2))

    def test_fail_closed(self):
        oid = b'a' * 40
        with patch.object(training, 'git') as git:
            for repo, pin in [('org/../name', oid.decode()), ('org/name', 'HEAD')]:
                with self.assertRaises(ValueError):
                    list(sampler.samples(Path(self.directory), [(repo, pin, 'c')]))
            git.assert_not_called()
        for raw in (oid + b' bad', oid + b' bad\0:100644 100644 a b M\0a.c\0', b'other bad\0'):
            with self.assertRaises(ValueError):
                list(sampler._page(raw, [oid], (b'.c',)))
        new = b'b' * 40
        bad = b'diff --git a/' + oid + b' b/' + new + b'\n@@ -3 +1 @@\n'
        with patch.object(training, 'git', return_value=bad), self.assertRaises(ValueError):
            sampler._ranges(None, oid, new, 2)
        header = oid + b' blob 2\n'
        with patch.object(training, 'git', side_effect=[header, header + b'a\n']):
            with self.assertRaises(ValueError):
                sampler._sources(None, [oid])


if __name__ == '__main__':
    unittest.main()
