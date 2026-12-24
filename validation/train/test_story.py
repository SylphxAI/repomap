import unittest
from unittest.mock import patch

import story_inputs as src


class Story(unittest.TestCase):
    def test_pins(self):
        src.check()
        with patch.object(src, 'PINS', src.PINS+src.PINS[:1]):
            with self.assertRaises(ValueError):
                src.check()

    def test_accept(self):
        body = 'Importing large documents with character transformations drops a whole section. Expected all chapters.'
        row = dict(opened=1, edited=2, author='scribe', title='Missing lines', body=body)
        self.assertEqual(src.accepted(row,3),row['title']+'\n\n'+body)
        for fields in [dict(edited=3),dict(opened=3),dict(edited=0),dict(author='scribe[bot]'),
                       dict(title='Try index%2Ejs'),dict(title='See /commit/1'),dict(title='User name'),
                       dict(title='See link to PR'),dict(body='```'+body+'```')]:
            self.assertIsNone(src.accepted(dict(row,**fields),3))

    def test_changes(self):
        raw = b':100644 100644 a b M\0pkg/a\tb.rs\0:100644 100644 a c M\0tests/main.rs\0'
        with patch.object(src.training,'git',return_value=raw):
            self.assertEqual(src.changes(None,None,None,('.rs',)),[('pkg/a\tb.rs',b'a',b'b')])
        with patch.object(src.training,'git',return_value=raw+b':000000 100644 0 b A\0src/add.rs\0'):
            self.assertEqual(src.changes(None,None,None,('.rs',)),[])

    def test_earliest(self):
        raw = (b'ab bb\x1f50 40 actor\x1fCloses #1\0ac bc bd\x1f45 44 actor\x1fMerge changes\0'
               b'ad be\x1f21 20 actor\x1fResolved #1 and resolved #2\0')
        with patch.object(src.training,'git',return_value=raw):
            self.assertEqual(src.history(None,None,{'ac':['1']}),{1:(45,'ac',44,'bc')})
