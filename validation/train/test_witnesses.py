from collections import Counter
import unittest
import intent
from witnesses import TestIndex,attribute,features,passages,score


class Check(unittest.TestCase):
    def test_features(self):
        tags = features(b'client.fooBar(my_msg)')
        self.assertTrue({b'foo',b'bar',b'foobar',b'.foobar',b'(foobar',b'client foobar'}<=tags)

    def test_require_example(self):
        self.assertFalse(list(passages(b'example of a class\n')))
        self.assertEqual(len(list(passages(b'assert result\n'*13))),2)

    def test_changes(self):
        i = TestIndex()
        i.refresh({'tests/a.py':b'c.resolve()', 'tests/b.py':b'choose()', 'src/main.py':b'resolve()'})
        self.assertEqual(i.count,2)
        self.assertEqual(i.rank('d.resolve()')[0][0][0],'tests/a.py')
        i.refresh({'tests/b.py':b'\0d.resolve()', 'src/main.py':b'resolve()'})
        self.assertEqual(i.count,0)
        self.assertEqual(i.df,Counter())
        self.assertEqual(i.rank('d.resolve()')[0],[])

    def test_names(self):
        i = TestIndex()
        i.refresh({'tests/pipe.rb':b'client.dispatch()', 'tests/client.rb':b'pipe()'})
        self.assertEqual([x[0][0] for x in i.rank('pipe')],['tests/client.rb','tests/pipe.rb'])

    def test_coupling(self):
        h = intent.build([('add',{'tests/a','engine','iface','tests/b'}),('edit',{'engine'})])
        self.assertEqual(attribute(h,[('tests/a',3.)]),['iface','engine'])
        self.assertEqual(attribute(h,[('tests/c',3.)]),[])

    def test_opportunity(self):
        s = score(list(range(15)),[0,3,22,23],[0,1,2],{22,9})
        self.assertEqual(s['multi_examples_2_beyond'],1)
        self.assertEqual(s['examples_swap'],0)
        self.assertEqual(s['names_any'],0)
        self.assertEqual(s['next_10_extra'],0)

    def test_cost(self):
        s = score(list(range(11)),[22,23],[],{8})
        self.assertEqual(s['examples_lost'],1)
        self.assertEqual(s['next_lost'],0)
        self.assertEqual(s['names_lost'],0)
        self.assertEqual(score([0],[3,4],[],{0,3,4})['examples_swap'],1)
