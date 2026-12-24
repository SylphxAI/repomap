"""Synthetic, hermetic checks for slice."""
import unittest
import warnings

import slice


class TestSlice(unittest.TestCase):
    def test_receivers_reexports_cycles_and_setup(self):
        files = {
            'src/kit/__init__.py': b'from .client import Client',
            'src/kit/client.py': b'''
from . import wire as w
class Client:
    def __init__(self): self.pipe = w.Pipe()
    def save(self): self._send()
    def _send(self): self.pipe.flush()
    def read(self): pass
''',
            'src/kit/wire.py': b'class Pipe:\n    def flush(self): self.flush()',
            'tests/example.py': b'''
from kit import Client as C
class TestStore:
    def setUp(self): self.client = C()
    async def test_diskFull(self): self.client.save()
    def test_load(self): self.client.read()
''',
        }
        idx = slice.build(files)
        self.assertEqual(slice.predict(idx, 'disk full'), ['src/kit/wire.py', 'src/kit/client.py'])
        self.assertEqual(slice.predict(idx, 'load'), ['src/kit/client.py'])
        self.assertEqual(slice.predict(idx, 'unrelated'), [])

    def test_contrast_and_test_helpers(self):
        files = {
            'shared.py': b'def run(): pass', 'rare.py': b'def make(): pass',
            'other.py': b'def noop(): pass',
            'tests/helpers.py': b'from rare import make\ndef prepare(): make()',
            'test_examples.py': b'''
import shared
from tests.helpers import prepare
from other import noop

def test_first(store):
    shared.run()
    prepare()
    assert 'truncated record'

def test_second(store): shared.run()
def test_third(): noop()
''',
        }
        self.assertEqual(slice.predict(slice.build(files), 'truncated'), ['rare.py', 'shared.py'])
        self.assertEqual(slice.predict(slice.build(files), 'third'), ['other.py'])

    def test_inert_and_silent(self):
        with warnings.catch_warnings(record=True) as caught:
            warnings.simplefilter('always')
            idx = slice.build({
                'test_x.py': b'import code\ndef test_alarm(): code.go()',
                'code.py': b'# coding: unknown\nraise SystemExit\ndef go(): return "\\q"',
                'bad.py': b'def !', 'nonutf.py': b'\xff', 'zero.py': b'\0',
                'other.txt': b'def test_alarm(): pass',
            })
            self.assertEqual(slice.predict(idx, 'alarm'), ['code.py'])
            self.assertFalse(caught)

    def test_snapshot_isolation_and_missing_evidence(self):
        files = {
            'check.py': b'def test_frozen():\n    import api as a\n    obj = a.Item()\n    obj.send()',
            'api.py': b'import sink\nclass Item:\n    def send(self): sink.put()',
            'sink.py': b'def put(): pass',
        }
        old = slice.build(files)
        files['api.py'] = b'class Item: pass'
        self.assertEqual(slice.predict(slice.build(files), 'frozen'), ['api.py'])
        del files['api.py']
        self.assertEqual(slice.predict(slice.build(files), 'frozen'), [])
        self.assertEqual(slice.predict(old, 'frozen'), ['api.py', 'sink.py'])
        self.assertEqual(slice.predict(slice.build({}), 'frozen'), [])

    def test_stable_cap_and_fusion(self):
        files = {f'm{i}.py': b'def go(): pass' for i in range(120)}
        files['test_calls.py'] = ''.join(
            f'def test_batch_{i}():\n' + ''.join(f'    import m{j}; m{j}.go()\n' for j in range(i, i+10))
            for i in range(0, 120, 10)).encode()
        past = slice.predict(slice.build(files), 'batch')
        self.assertEqual(len(set(past)), 100)
        self.assertEqual(past, sorted(files)[:100])
        self.assertEqual(slice.predict(slice.build(dict(reversed(files.items()))), 'batch'), past)
        self.assertEqual(slice.combine(['x', 'y'], ['x', 'z']), ['x', 'y', 'z'])


if __name__ == '__main__':
    unittest.main()
