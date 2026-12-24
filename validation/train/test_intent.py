from pathlib import Path
from tempfile import TemporaryDirectory
import subprocess
import unittest
import intent


class TestIntent(unittest.TestCase):
    def test_exact_ancestors_only(self):
        with TemporaryDirectory() as work:
            def git(*args):
                return subprocess.check_output(['git', '-c', 'core.hooksPath=/dev/null',
                    '-c','user.name=Synthetic','-c','user.email=s@example.invalid',*args],cwd=work)
            git('init','--template=','-q')
            def change(path, message):
                (Path(work)/path).write_text(message)
                git('add','--',path)
                git('commit','-qm',message)
                return git('rev-parse','HEAD').decode().strip()
            change('root','scratch')
            change('C','fix LostHeader')
            change('src','parser')
            base = change('\n:1','C')
            change('src','lost header')
            records = list(intent.records(git,base,{'C','src','\n:1','root'}))
            self.assertEqual(records,[('C',{'\n:1'}),('parser',{'src'}),('fix LostHeader',{'C'})])
            self.assertEqual(intent.predict(intent.build(records),'missing header'),['C'])

    def test_no_refs(self):
        with self.assertRaises(ValueError):
            list(intent.records(None,'HEAD',{}))

    def test_history_unavailable(self):
        self.assertEqual(intent.combine(['a','b'],[]),['a','b'])
        self.assertEqual(intent.predict(intent.build([]),'lost header'),[])
