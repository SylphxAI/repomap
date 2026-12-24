import unittest
import channel


class TestChannel(unittest.TestCase):
    def test_redirect(self):
        files={'fn1':b'connection open protocol','fn2':b'parse',
               'fn3':b'list upload files','fn4':b'store'}
        tasks=[('connection open protocol',{'fn2'}),('list upload files',{'fn4'})]*40
        model=channel.channel(files,tasks)
        for i,j in [('fn1','fn2'),('fn3','fn4')]:
            residual,order=channel.predict(model,[i])
            self.assertEqual(order[0],j)
            self.assertLess(residual[i],0)
            self.assertGreater(residual[j],0)
            self.assertEqual(channel.combine([i],residual,order)[0],j)

    def test_fallback(self):
        paths=['b','a','c']
        model=channel.channel(dict.fromkeys(paths,b''),[])
        self.assertEqual(channel.combine(paths,*channel.predict(model,paths)),paths)
        self.assertEqual(channel.combine([], *channel.predict(None,[])),[])

    def test_already_explained(self):
        model=channel.channel({'one':b'XrayOutput','two':b''},[('Show Xray Output',{'one'})]*50)
        self.assertEqual(channel.predict(model,['one']),({'one':0.,'two':0.},[]))
