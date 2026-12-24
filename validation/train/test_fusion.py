import unittest
import fusion


class Test(unittest.TestCase):
    def test_orders(self):
        row=dict(group='dev',repo='one',gold={'foo':None,'test':None},tests=['test'],
                 orders=[[['foo'],['test','foo'],[],['foo','test']], [['foo'],[],list('0123456789')+['foo'],['foo']]])
        result=fusion.report([row])
        files=result['dev_files']
        core=result['dev_core']
        self.assertEqual(files['control']['all10'],0)
        self.assertEqual(files['heading']['multi10'],1)
        self.assertEqual(files['heading']['recovered'],1)
        self.assertEqual(core['control']['multi10'],0)
        self.assertEqual(core['heading']['evicted'],1)
        self.assertEqual(core['ballot']['evicted'],0)
        self.assertEqual(core['ballot']['losses'],1)
        self.assertEqual(core['both']['all10'],1)
