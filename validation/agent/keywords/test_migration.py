import ast
import unittest
import migration as m


def response(text,finish='stop'):
    return dict(choices=[dict(message=dict(content=text),finish_reason=finish)])


class Migration(unittest.TestCase):
    def setUp(self):
        self.t=dict(file='util.py',name='push',keep=1,names=['dest','value','force','workers'])
        self.files={'x.py':'import util\nutil.push(a, b)\nd.push(a, b)\nutil.push(z, f(), g(), workers=1)'}
        self.sites=[('x.py',v.value) for v in ast.parse(self.files['x.py']).body[1:]]
        self.oracle=dict(self.t,gold=self.sites[::2],definition=ast.parse('def push(dest,value,force=False,workers=1): pass').body[0])

    def act(self,text):
        edits=m.actions(self.t,self.sites,[0,1,2],response(text))
        return m.tools.judge(self.oracle,self.sites,self.files,edits)

    def test_exact(self):
        self.assertEqual(self.act('value YNY'),'pass')
        self.assertNotEqual(self.act('force YNY'),'pass')
        self.assertNotEqual(self.act('dest YNY'),'pass')
        self.assertNotEqual(self.act('workers YNY'),'pass')

    def test_membership(self):
        for letters in ['YYY','NYY','YNN','NNN']:
            self.assertEqual(self.act('value '+letters),'locations')

    def test_invalid(self):
        for text in ['x NNN','value NY','value XYN','value YES']:
            self.assertEqual(self.act(text),'invalid')
        self.assertEqual(m.actions(self.t,self.sites,[2],response('value Y','length')),{2:None})

    def test_prompt(self):
        req=m.request(self.t,self.sites,[0,2],0)
        self.assertEqual(req['grammar'].count('[YN]'),2)
        self.assertNotIn('value',req['grammar'])
        self.assertNotIn('d.push',req['messages'][0]['content'])
        self.assertEqual(m.batches(list(range(9))),[list(range(8)),[8]])


if __name__=='__main__':unittest.main()
