"""Offline, synthetic checks. Never contact an upstream or execute sample files."""

import unittest
from unittest.mock import patch

from python_dev import panel


REPO = 'kivy/kivy'
REPORT = dict(title='Panel text', author={'__typename': 'User', 'login': 'reader'},
              closed=True, createdAt='2020-01-01T00:00:00Z', lastEditedAt=None,
              timelineItems={'nodes': []}, body='The window stays empty when I click '
              'the button after enlarging the panel. I expected a larger drawing.')
LATE = '2020-01-01T00:00:01Z'
CUTOFF = panel.reports.stamp(LATE)


class PanelTest(unittest.TestCase):
    def test_strictly_earlier(self):
        self.assertEqual(panel.query(REPORT, CUTOFF), REPORT['title'] + '\n\n' + REPORT['body'])
        for change in (dict(createdAt=LATE), dict(lastEditedAt=LATE),
                       dict(timelineItems={'nodes': [{'createdAt': LATE}]}),
                       dict(closed=False), dict(author={'__typename': 'Bot'})):
            self.assertIsNone(panel.query(dict(REPORT, **change), CUTOFF))

    def test_exclude(self):
        for term in ('view.PY', 'a%2Epy', 'pull request', 'PR #23', 'x/pull/42',
                     'security', 'privacy', 'passwd', '/home/somebody/', 'token'):
            self.assertIsNone(panel.query(dict(REPORT, title=term), CUTOFF))

    def test_git_links(self):
        def record(msg):
            return (b'a' * 40 + b' ' + b'b' * 40 + b' 3 2 Human\x1f' + msg + b'\0')
        log = b''.join(map(record, [b'fixes: #3', b'closed #3', b'resolves #4',
                                    b'fixes #5, closes #6', b'fix #7: privacy']))
        with patch.object(panel.training, 'git', return_value=log):
            rows = dict(panel.history(None, None))
        self.assertEqual(set(rows), {3, 4})
        self.assertEqual(rows[3], dict(fix='a' * 40, base='b' * 40, cutoff=2))

    def test_corpus_not_filtered_by_labels(self):
        row = dict(repo=REPO, base='before', fix='after')
        paths = ('tests/test_gui.py', 'kivy/tests/gui.py', 'kivy/conftest.py',
                 'kivy/generated/gui.py', 'kivy/vendor/tool.py', 'tools/gui.py')
        files = {f'kivy/{n}.py': b'x' for n in range(180)}
        files.update(dict.fromkeys(paths, b''))
        with patch.object(panel.training, 'snapshot', return_value=({}, files)) as read:
            self.assertIs(panel.snapshot(None, row), files)
            read.assert_called_once_with(None, 'before', ('.py',))
        self.assertFalse(any(panel.production(REPO, path) for path in paths))
        self.assertTrue(panel.production(REPO, 'kivy/gui.py'))
        with patch.object(panel.training, 'snapshot', return_value=({}, {'kivy/gui.py': b'x'})):
            self.assertIsNone(panel.snapshot(None, row))
        with patch.object(panel.reports, 'gold', return_value={'kivy/gui.py': [(5, 6)]}), \
             patch.object(panel.training, 'git', side_effect=[b'x', b'# generated from data']):
            self.assertIsNone(panel.gold(None, row))

    def test_report_and_label_drift(self):
        commit = dict(base='before', fix='after', cutoff=CUTOFF)
        q = panel.query(REPORT, CUTOFF)
        labels = {'kivy/gui.py': [(1, 1)]}
        row = dict(repo=REPO, pin='pin', issue=1, **commit, **panel.metadata(REPORT, q, labels))
        with (patch.object(panel, 'history', return_value=[(1, commit)]),
              patch.object(panel.reports, 'reports', return_value=[(1, REPORT)]),
              patch.object(panel, 'gold', return_value=labels),
              patch.object(panel, 'snapshot', return_value={'kivy/gui.py': b'x'})):
            sample, = panel.replay(None, REPO, [row])
            self.assertEqual(sample[3], [(q, labels)])
            for key in ('sha256', 'gold_sha256', 'base', 'opened'):
                with self.assertRaises(ValueError):
                    list(panel.replay(None, REPO, [{**row, key: 'drift'}]))
