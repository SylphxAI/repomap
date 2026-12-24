"""Synthetic, offline tests. Build a bare object database, not a checkout."""

from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

import constellation_inputs as sampler
import training


class ConstellationTests(unittest.TestCase):
    def setUp(self):
        repo = TemporaryDirectory()
        self.addCleanup(repo.cleanup)
        self.directory = repo.name
        training.git(self.directory, 'init', '-q', '--bare', '--template=')

    def commit(self, title, source, *parents):
        entries = []
        for path, content in source.items():
            mode, data = content if isinstance(content, tuple) else ('100644', content)
            oid = training.git(self.directory, 'hash-object', '-w', '--stdin', data=data).strip()
            entries.append(mode.encode() + b' blob ' + oid + b'\t' + path.encode() + b'\0')
        tree = training.git(self.directory, 'mktree', '-z', data=b''.join(entries)).strip()
        args = [arg for parent in parents for arg in ('-p', parent)]
        return training.git(self.directory, '-c', 'user.name=Test', '-c', 'user.email=t@example.invalid',
                            'commit-tree', tree, *args, data=title.encode()).strip().decode()

    def groups(self, pin):
        return list(sampler._groups(self.directory, pin, (b'.c',)))

    def test_merge_first_parent_and_old_regular_sources_only(self):
        odd = '\n:odd\t.c'
        source = {'a.c': b'a', odd: b'b', 'a.h': b'h', 'gone.c': b'g', 'type.c': b'x',
                  'link.c': ('120000', b'a.c'), 'mode.c': b'm'}
        root = self.commit('root', source)
        left = self.commit('left', {**source, 'a.c': b'changed'}, root)
        right = self.commit('right', {**source, 'a.c': b'final', odd: b'new'}, root)
        merged = self.commit('merge result', {'a.c': b'final', odd: b'new', 'a.h': b'H',
                             'added.c': b'new', 'type.c': ('120000', b'a.c'),
                             'link.c': ('120000', b'mode.c'), 'mode.c': ('100755', b'm')}, left, right)
        (base, files, cases), = self.groups(merged)
        self.assertEqual(base, left)
        self.assertEqual(files, {'a.c': b'changed', odd: b'b', 'gone.c': b'g',
                                 'type.c': b'x', 'mode.c': b'm'})
        self.assertEqual(cases, [('merge result', (odd, 'a.c'))])

    def test_drift_expiry_and_paging(self):
        data = {x + '.c': b'old' for x in 'abcdefgh'}
        root = self.commit('root', data)
        parents = [root]
        for i, paths in enumerate(('ab', 'ace', 'cd', 'ab', '', '', 'fg')):
            data.update({p + '.c': bytes([65 + i]) for p in paths})
            parents.append(self.commit(f'subject {i}', data, parents[-1]))
        with (patch.object(sampler, '_PAGE', 2), patch.object(sampler, '_MIN_GAP', 3),
              patch.object(sampler, '_MAX_AGE', 4)):
            first, second = self.groups(parents[-1])
            self.assertEqual(first[0], root)
            self.assertEqual(first[2], [('subject 0', ('a.c', 'b.c'))])
            self.assertEqual(second[0], parents[3])
            self.assertEqual(second[2], [('subject 3', ('a.c', 'b.c')),
                                         ('subject 6', ('f.c', 'g.c'))])
            self.assertEqual(first[1]['a.c'], b'old')
            self.assertEqual(second[1]['a.c'], b'B')
            self.assertIs(first[1]['h.c'], second[1]['h.c'])
            with patch.object(sampler, '_LIMIT', 4), patch.object(sampler, '_MAX_AGE', 3):
                first, second = self.groups(parents[-1])
                self.assertEqual((first[0], second[0]), (parents[3], parents[6]))

    def test_whole_labels_and_subject_exclusions(self):
        data = {f'{i}.c': b'old' for i in range(11)}
        data['binary.c'] = b'\0'
        parent = self.commit('root', data)
        for i, title in enumerate(['', 'fix security', 'remove credential', 'name@example.invalid',
                                   '-option', 'oversized', 'binary change', 'valid']):
            keys = list(data)[:{'oversized': 11, 'valid': 10}.get(title, 2)]
            if title == 'binary change':
                keys.append('binary.c')
            data.update({k: str(i).encode() for k in keys})
            parent = self.commit(title, data, parent)
        with patch.object(sampler, '_MIN_GAP', 1):
            (_, _, cases), = self.groups(parent)
        self.assertEqual(cases, [('valid', tuple(list(data)[:10]))])

    def test_public_stream_and_cleanup(self):
        repo, pin, _ = training.PINS[3]
        group = ('base', {'a.c': b'a', 'b.c': b'b'}, [('topic', ('a.c', 'b.c'))])
        with (patch.object(training, 'git') as git,
              patch.object(sampler, '_groups', return_value=iter([group])) as groups):
            stream = sampler.samples(Path(self.directory), training.PINS[3:4])
            self.assertEqual(next(stream), (repo, *group))
            directory, args_pin, suffixes = groups.call_args.args
            self.assertEqual((args_pin, suffixes), (pin, (b'.js', b'.ts')))
            self.assertTrue(Path(directory).is_dir())
            self.assertEqual(git.call_args.args, (directory, 'fetch', '-q', '--depth=6501',
                             '--no-tags', '--no-recurse-submodules', '--no-auto-maintenance',
                             f'https://github.com/{repo}.git', pin))
            stream.close()
            self.assertFalse(Path(directory).exists())

    def test_fail_closed(self):
        oid = b'a' * 40
        for raw in (oid + b' bad', oid + b' bad\0:100644 100644 a b M\0', b'other bad\0'):
            with self.assertRaises(ValueError):
                sampler._page(raw, [oid], (b'.c',))
        for name, size in [(b'../a.c', 1), (b'a.c', 50000001)]:
            entry = b'100644 blob ' + oid + b' %d\t%s\0' % (size, name)
            with (patch.object(training, 'git', return_value=entry) as git,
                  self.assertRaises(ValueError)):
                sampler._snapshot(None, oid, (b'.c',), {})
            git.assert_called_once()
        with patch.object(training, 'git') as git:
            for repo, pin in [('org/../name', oid.decode()), ('org/name', 'HEAD')]:
                with self.assertRaises(ValueError):
                    list(sampler.samples(Path(self.directory), [(repo, pin, 'c')]))
            git.assert_not_called()


if __name__ == '__main__':
    unittest.main()
