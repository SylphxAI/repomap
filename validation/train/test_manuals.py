import subprocess
import tempfile
import unittest
from unittest.mock import patch

import manuals as m


class Manuals(unittest.TestCase):
    def test_synthetic_tree(self):
        for bare in (False, True):
            with tempfile.TemporaryDirectory() as work:
                def git(*args, data=b''):
                    return subprocess.check_output(['git', *args], cwd=work, input=data).strip()

                git('init', '-q', *(['--bare'] if bare else []))
                rows = []
                for name, body in [(b'a\n\tb.md', b'Frozen channels: `thawStream`'),
                                   (b'd.rst', b'Guide\n-----\nTangled threads: :func:`detangle`'),
                                   (b'e.adoc', b'Broken glass\n[source]\n----\nmend()\n----'),
                                   (b'CHANGELOG.md', b'Frozen `bogus`'),
                                   (b'link.md', b'Frozen `bogus`'),
                                   (b'other.txt', b'Frozen `bogus`'),
                                   (b'n.md', b'Frozen `bogus`\0')]:
                    mode = b'120000' if name == b'link.md' else b'100644'
                    oid = git('hash-object', '-w', '--stdin', data=body)
                    rows.append(mode+b' blob '+oid+b'\t'+name+b'\0')
                base = git('mktree', '-z', data=b''.join(rows)).decode()
                files = {'a': b'thawStream()', 'z': b'fn thawStream()', 'c': b'detangle',
                         'b': b'thawStream()', 'd': b'mend', 'bad': b'bogus Frozen'}
                idx = m.build(work, base, files)
                self.assertEqual(m.predict(idx, 'Frozen'), ['z', 'a', 'b'])
                self.assertEqual(m.predict(idx, 'tangled'), ['c'])
                self.assertEqual(m.predict(idx, 'glass'), ['d'])
                self.assertEqual(m.predict(idx, 'thawStream'), [])
                self.assertEqual(m.predict(idx, 'irrelevant'), [])

    def test_selection(self):
        def row(i, name):
            return b'100644 blob %040x 5\t%s\0' % (i, name)
        tree = b''.join(row(i, name) for i, name in enumerate([
            b'vendor/a.md', b'docs/_build/x.rst', b'.github/a.md', b'release-notes.adoc',
            b'guide.md', b'other.md']))
        with patch.object(m, 'TOTAL', 5), patch.object(m, '_git') as git:
            git.side_effect = [tree, b'%040x blob 5\nhello\n' % 4]
            self.assertEqual(list(m._pages(None, 'f'*40)), [(b'hello', False)])
            self.assertEqual(git.call_args.args[2], b'%040x\0' % 4)

    def test_invalid_base(self):
        for base in ('HEAD', '-h', 'a'*40+'^'):
            with self.assertRaises(ValueError):
                m.build(None, base, {})

    def test_nearby_only(self):
        page = b'orchards\n```\nprune()\n```\n' + b'padding\n'*200 + b'boats `sail`'
        with patch.object(m, '_pages', return_value=[(page, False)]):
            idx = m.build(None, None, {'p': b'prune', 's': b'sail'})
        self.assertEqual(m.predict(idx, 'orchards'), ['p'])
        self.assertEqual(m.predict(idx, 'boats'), ['s'])
