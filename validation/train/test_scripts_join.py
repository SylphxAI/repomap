from collections import Counter
from unittest import TestCase

import scripts_join as j
from scripts_eval import tally


class JoinTest(TestCase):
    def setUp(self):
        self.files={'a':b'def greeter():','b':b'greeting = (\n greeter()\n)'}
        self.gold={'a':[(1,1)],'b':[(1,3)]}
        self.q='greeter'

    def train(self,repos):
        return j.grammar((repo,None,self.files,[(self.q,self.gold)]) for repo in repos)[1]

    def test_support(self):
        self.assertFalse(self.train('aaa'))
        self.assertEqual(self.train('aba')['declare',True,'call'],[(1,1,3)])

    def test_unseen(self):
        files={'x':b'def pingback():','y':b'\nmsg = (\n pingback()\n)'}
        index=j.Join(files,self.train('ab'))
        self.assertEqual(index.proposals('pingback',['x'],set()),[('y',2,4)])
        self.assertFalse(index.proposals('other',['x'],set()))
        self.assertFalse(index.proposals('pingback',['x'],{'y'}))
        self.assertFalse(j.Join(dict(files,y=b'pingback()'),self.train('ab')).proposals('pingback',['x'],set()))

    def test_over_budget(self):
        c=Counter()
        tally(c,dict.fromkeys('abcdefghijk'),list('abcdefghij'),[('k',3,5)])
        self.assertFalse(c['rescue_None'])
        tally(c,self.gold,['a'],[('c',1,3),('b',1,3)])
        self.assertEqual((c['rescue_1'],c['rescue_5'],c['exact_any_10'],c['exact_all_10']),(0,1,1,0))

    def test_case(self):
        files=dict(self.files,a=b'def Greeter():')
        self.assertFalse(j.scripts(files,self.q,self.gold))
