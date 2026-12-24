import unittest
import route as r


class TestRoute(unittest.TestCase):
    def test_action(self):
        self.assertEqual(r.decode([1,4,8],'INFO:db YNY','stop'),(['INFO:db','INFO:db'],[1,8]))
        self.assertEqual(r.decode([0],'WARN:fs N','stop'),([],[]))
        self.assertEqual(r.decode([0],'INFO:db Y','length'),(None,None))
        for action in [' DEBUG:net Y','WARN:io Y','INFO:db ','INFO:ui Y Y','INFO:db NY','WARN:fs Y\n']:
            self.assertEqual(r.decode([0],action,'stop'),(None,None))

    def test_message(self):
        cases=set()
        for i in range(500):
            task=dict(Package='example',Target=str(i))
            message,tag=r.sample.stimulus(task)
            self.assertEqual(r.sample.stimulus(dict(task,Hits=[42])),(message,tag))
            self.assertEqual(r.decode([0],tag+' Y','stop'),([tag],[0]))
            cases.add((message,tag))
            for k,v in [('warn','WARN:'),('inform','INFO:'),('error','ERROR:'),('debug','DEBUG:'),
                        ('file system',':fs'),('interface',':ui'),('database',':db'),('network',':net')]:
                self.assertEqual(k in message,v in tag)
        self.assertEqual(len(cases),16)
