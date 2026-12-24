import json
import unittest
import py13 as p


class TestReplay(unittest.TestCase):
    def test_controls(self):
        files,gold=p.prepare()
        self.assertEqual(len(files),555)
        self.assertEqual(len(gold),16)
        for path,n,_ in p.CASES:
            self.assertTrue(p.shape(files[path].split('\n')[n-1]))

    def test_match(self):
        row=dict(answer=json.dumps(dict(path='a',line=5,statement='if x > 0:')))
        self.assertEqual('match',p.verdict(row,('a',5),True,p.shape('if x>0:')))
        self.assertEqual('location',p.verdict(row,('a',5),False,p.shape('if x>0:')))
        self.assertEqual('statement',p.verdict(row,('a',5),True,p.shape('if x>=0:')))
        self.assertIsNone(p.shape('x = 1; y = 2'))

    def test_spans(self):
        files={'a':'\n'.join(['line '*12]*150+['rare_identifier()'])}
        data=dict(hits=[dict(file='a',symbol=dict(line=1,end=151))])
        text,seen=p.windows(data,files,'rare_identifier')
        self.assertIn(('a',151),seen)
        self.assertLessEqual(len(text.encode()),3000)
        self.assertIn('151: rare_identifier()',text)
