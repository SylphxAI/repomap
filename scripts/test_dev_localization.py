import hashlib
import json
import unittest
from pathlib import Path
from unittest.mock import Mock, patch

import dev_localization as dev


class DevLocalization(unittest.TestCase):
    def test_pins(self):
        rows = dev.pins()
        self.assertGreaterEqual(len(rows), 80)
        self.assertEqual({row['repo'] for row in rows}, set(dev.SCOPES))

    def test_report_hash(self):
        pin = dict(repo='a/b', issue='1', report_sha256=hashlib.sha256(b'x\n\ny\nz').hexdigest())
        with patch.object(dev, 'run', return_value=b'{"title":" x ","body":"y\\r\\nz"}'):
            self.assertEqual(dev.report(pin, None), 'x\n\ny\nz')
            pin['report_sha256'] = '0' * 64
            with self.assertRaisesRegex(ValueError, 'report changed'):
                dev.report(pin, None)

    def test_reject_links_and_traversal(self):
        for mode, name in [(b'120000', b'a.c'), (b'100644', b'../a.c'), (b'100644', b'/a.c')]:
            git = Mock(return_value=mode + b' blob a\t' + name + b'\0')
            with self.assertRaises(ValueError):
                dev.source_tree(git, 'a', r'.+\.c')

    def test_paired_search_contract(self):
        files = {'a.c': b'a', 'b.c': b'b', 'c.c': b'c', 'd.c': b'd'}
        query = 'x\n--flag y'

        def fake(binary, command, text, *args, cwd, env):
            self.assertEqual((command, text), ('search', query))
            self.assertEqual(args, ('--limit', '100', '--json', '-C', cwd))
            self.assertEqual(env['REPOMAP_EMBED'], '0')
            self.assertEqual({p.name: p.read_bytes() for p in cwd.iterdir()}, files)
            return json.dumps(dict(query=query, hits=[{'file': c + '.c'} for c in 'aabcd']))

        with patch.object(dev, 'run', fake):
            scores = dev.search(Path('fake'), query, files, {'b.c', 'd.c'})
        self.assertEqual(scores['rr10'], 0.5)
        self.assertEqual(scores['acc1'], 0)
        self.assertEqual(scores['acc3'], 1)
        self.assertEqual(scores['recall3'], 0.5)
        self.assertEqual(scores['all5'], 1)
        self.assertEqual(dev.score([], {'a.c'}, files)['acc10'], 0)
        with self.assertRaisesRegex(ValueError, 'unknown search hit'):
            dev.score([{'file': 'alien'}], {'a.c'}, files)


if __name__ == '__main__':
    unittest.main()
