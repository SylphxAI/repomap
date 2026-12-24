from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory
import unittest
import numpy as np

import currents
import deltas as d
import deltas_fit as fit
import intent


class Deltas(unittest.TestCase):
    def test_tokens(self):
        before = d.counts(b'OldName foo foo OldName snake_case')
        after = d.counts(b'oldName foo newName snake_case')
        self.assertEqual(set(before),intent.words('OldName foo OldName snake_case'))
        self.assertEqual(d.difference(before,after),({'newname','new'},{'oldname','old','foo'}))

    def test_scope_and_history(self):
        with TemporaryDirectory() as work:
            def git(*args):
                return subprocess.check_output(['git', '-c', 'core.hooksPath=/dev/null',
                    '-c','user.name=Synthetic','-c','user.email=s@example.invalid',*args],cwd=work)
            git('init','--template=','-q')
            def commit(title,files):
                for name,data in files.items():
                    (Path(work)/name).write_bytes(data)
                git('add','.')
                git('commit','-qm',title)
                return git('rev-parse','HEAD').decode().strip()
            commit('initial',{'x':b'Header Header','y':b'Later','w':b'data','b':b'\0data','z':b'orig'})
            commit('security',{'y':b'unseen'})
            base = commit('change',{'x':b'Header','b':b'New','z':b'also','w':b'outside','a':b'first'})
            commit('future',{'x':b'Next'})
            repo = Path(work)/'.git'
            paths = {'x','y','b','z','a'}
            source,edits = d.history(repo,base,paths,{})
            self.assertEqual(source,currents.history(repo,base,paths))
            self.assertEqual(edits[1],{'header':1,'also':1,'orig':1})
            self.assertEqual(edits[2],{'x':1,'z':1})
            x,outside = d.signals(edits,'header',['z','y','b','a'])
            self.assertEqual(outside,['x'])
            self.assertTrue(x[0,17]>0 and x[0,10]==0)
            self.assertTrue((x[1:]==0).all())

    def test_frequency_and_width(self):
        pair = ('a','b')
        cache = {pair:({'added'},{'old'})}
        edits = d.index([('',dict.fromkeys('xyz',pair)),('',dict.fromkeys(range(17),pair))],cache)
        self.assertEqual(edits[1],{'added':1,'old':1})
        x,outside = d.signals(edits,'added',['x','z'])
        self.assertEqual(x.shape,(2,52))
        self.assertTrue(x[0,18]>0)
        self.assertEqual(outside,['y'])
        blank,outside = d.signals(edits,'unrelated',['x'])
        self.assertTrue((blank==0).all())
        self.assertEqual(outside,[])

    def test_invalid_object(self):
        raw = b'\0C\0test\0:100644 100644 bad also-bad M\0x\0'
        with self.assertRaises(ValueError):
            list(intent.changesets(lambda *args: raw,'a'*40,{'x'}))

    def test_rank_and_gate(self):
        self.assertEqual(fit.select(np.zeros(1)),[0])
        self.assertEqual(fit.select(np.arange(20)),[0,1,19,18,17,16,15,14,13,12])
        self.assertEqual(fit.select(np.ones(20)),list(range(10)))
        s = dict(queries=1922,multi=661,native_all10=1108,native_multi10=191,deltas_all10=1205,
                 native_better=3,native_worse=2,subjects_all10=1199,deltas_multi10=226,subjects_multi10=200)
        self.assertTrue(fit.gate(s))
        self.assertFalse(fit.gate(dict(s,deltas_all10=1204)))
        self.assertFalse(fit.gate(dict(s,deltas_multi10=225)))
        self.assertFalse(fit.gate(dict(s,native_worse=3)))
