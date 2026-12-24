"""Offline controls. No model or CLI invocation."""
import unittest
from history_cases import CASES, check, grade
from historical import blocks, render, usage


class HistoricalTests(unittest.TestCase):
    def test_release_controls(self):
        self.assertEqual(len(check()), 554)
        self.assertEqual(sum(len(c[-1]) for c in CASES),174)

    def test_untrusted_or_invalid(self):
        case = CASES[0]
        prefix = 'logging/handlers.py:302: if '
        for expr in ('r <= 0 or f()', 'unknown', 'r.__class__', 'r ** 10000',
                     'r << 9999', 'r < 0', 'True', 'r <= 0 #', 'r <= 0:\npass',
                     'r <= 0 or (lambda: 1)()', 'r <= 0 or ' + '0+'*100+'1'):
            self.assertNotEqual(grade(case, prefix + expr + ':', True),'pass',expr)
        self.assertEqual(grade(case,prefix+'r < 1:',True),'pass')
        self.assertEqual(grade(case,prefix.replace('302','303')+'r < 1:',True),'location')

    def test_visibility(self):
        data = {'targets':[{'anchor':{'path':'x.py','start':5}},
                           {'anchor':{'path':'y.py','start':7},'code':'def run():\n    pass'}]}
        text,seen = render(blocks(data,{},True))
        self.assertEqual(seen,{('y.py',7),('y.py',8)})
        self.assertNotIn('x.py',text)
        hit = {'file':'y.py','symbol':{'line':1,'end':2}}
        text,seen = render(blocks({'hits':[hit]*2},{'y.py':'first\n'+'é'*3300},False))
        self.assertEqual(seen,{('y.py',1)})
        self.assertLessEqual(len(text.encode()),6500)
        self.assertIsNone(usage([{}]))


if __name__ == '__main__':
    unittest.main()
