import unittest
import migrate as m


class Test(unittest.TestCase):
    def test_patch(self):
        files={'a':['def g(a):','    return a+a'],'b':['g(a=a)']}
        text,table=m.present([('a',1,5),('b',1,1)],files,'a')
        self.assertIn('3|g(a=a)',text)
        selection=m.parse('1:1 2:1 2:2 3:1',table)
        goal={'a':m.ast.dump(m.ast.parse('def g(b): return b+b')),'b':m.ast.dump(m.ast.parse('g(b=a)'))}
        self.assertEqual('pass',m.grade(files,goal,'a','b',selection))
        self.assertNotEqual('pass',m.grade(files,goal,'a','b',selection|{('b',1,2)}))
        with self.assertRaises(KeyError):
            m.parse('4:1',table)

    def test_controls(self):
        self.assertEqual(20,len(list(m.cases())))
