import unittest
from pathlib import Path
from tempfile import TemporaryDirectory
import subprocess
import lineage


class Origin(unittest.TestCase):
    def test_origins(self):
        with TemporaryDirectory() as root:
            def git(*args):
                return subprocess.check_output(['git','-c','core.hooksPath=/dev/null',
                    '-c','user.name=Synthetic','-c','user.email=s@example.invalid',*args],cwd=root)
            git('init','--template=','-q')
            p='-first name\nnext'
            def change(body,name):
                (Path(root)/p).write_bytes(body)
                git('add','--',p)
                git('commit','-qm',name)
                return git('rev-parse','HEAD').strip()
            change(b'base\na\nb\nc','root')
            first=change(b'base\nfirst\nsecond\nc','target method')
            data=b'base\nfirst\nsecond\nlast'
            base=change(data,'other')
            change(b'future','privatefuture')
            work=Path(root)/'.git'
            revs,terms,idf=lineage.history(work,base.decode())
            self.assertNotIn('privatefuture',idf)
            spans=lineage.groups(work,revs,terms,p,data)
            self.assertEqual(spans,[(2,3,first),(4,4,base)])
            hit=lambda a,b:dict(path=p,start=a,end=b)
            plan,pools=lineage.predict('target method',[hit(1,4),hit(3,3)],terms,idf,{p:spans})
            self.assertEqual(plan,[hit(2,3),hit(3,3)])
            self.assertEqual(pools,[[(p,2,3),(p,4,4)],[]])
            with self.assertRaises(ValueError):
                lineage.groups(work,revs,terms,p,b'')

    def test_ref(self):
        with self.assertRaises(ValueError):
            lineage.history(None,'HEAD')
