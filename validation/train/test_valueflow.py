"""Hermetic synthetic examples; no repository or external inputs."""
from contextlib import redirect_stderr, redirect_stdout
import io
import unittest
from unittest.mock import patch
import warnings

import valueflow


class ValueFlowTest(unittest.TestCase):
    def index(self, files):
        idx = valueflow.Index()
        idx.refresh(files)
        return idx

    def test_scoped_argument_and_paired_control(self):
        idx = self.index({
            'entry.py': b'''
import hub as h
def record(payload, timeout=0):
    copy = str(payload).strip()
    return h.send(delay=timeout, packet=copy)
''',
            'hub.py': b'''
import clock, wire
def send(*, delay, packet):
    clock.wait(delay)
    return wire.encode(packet)
''',
            'clock.py': b'def wait(seconds): pass',
            'wire.py': b'def encode(text): return text',
        })
        for query in ('record(payload="a,b")', 'record([1, 2])', 'record payload', 'payload'):
            self.assertEqual(idx.rank(query), ['entry.py', 'hub.py', 'wire.py'])
        self.assertEqual(idx.rank('record(timeout=1)'), ['entry.py', 'hub.py', 'clock.py'])
        for query in ('record(payload=1)', 'record(timeout=2)'):
            self.assertEqual(idx.rank(query, collapsed=True), ['entry.py', 'hub.py', 'clock.py', 'wire.py'])
        self.assertEqual(idx.rank('record(payload=1)'), ['entry.py', 'hub.py', 'wire.py'])

    def test_binding_and_return_to_correct_caller_only(self):
        idx = self.index({
            'api.py': b'''
import choose, first, second
def run(token):
    a = choose.pick(None, token)
    b = choose.pick(token, None)
    first.show(a)
    second.show(b)
''',
            'choose.py': b'def pick(x, y): return y',
            'first.py': b'def show(v): pass',
            'second.py': b'def show(v): pass',
            'unrelated.py': b'import choose\ndef side(): return choose.pick(0, 0)',
        })
        self.assertEqual(idx.rank('run(1)'), ['api.py', 'choose.py', 'first.py'])
        self.assertEqual(idx.rank('run(1)', True), ['api.py', 'choose.py', 'first.py', 'second.py'])

    def test_overwrite_control_and_guarded_return(self):
        idx = self.index({
            'main.py': b'''
import before, after, wrong, core
def process(mode, other):
    copy = mode
    copy = other
    wrong.ignore(copy)
    if mode:
        before.notice()
        return
    if core.ready(mode):
        after.notice()
''',
            'wrong.py': b'def ignore(obj): pass',
            'before.py': b'def notice(): pass',
            'core.py': b'def ready(flag): return flag',
            'after.py': b'def notice(): pass',
        })
        self.assertEqual(set(idx.rank('process(mode=1)')), {'main.py', 'before.py', 'after.py', 'core.py'})
        self.assertEqual(idx.rank('process(other=1)'), ['main.py', 'wrong.py'])

    def test_matched_goal_rewards_shared_bridge_and_endpoints(self):
        idx = self.index({
            'entry.py': b'''
import a, b, decoy
def submit(raw):
    a.left(raw)
    b.right(raw)
    decoy.audit(raw)
''',
            'a.py': b'import shared\ndef left(x): shared.check(x)',
            'b.py': b'import shared\ndef right(x): shared.check(x)',
            'shared.py': b'import sink\ndef check(value): return sink.decode(value)',
            'sink.py': b'''
def decode(text):
    if not text:
        raise ShapeError('truncated packet')
    return 'accepted'
''',
            'decoy.py': b'def audit(text): pass',
        })
        for target in ('ShapeError', 'truncated packet', 'accepted', 'decode'):
            order = idx.rank('submit(42) ' + target)
            self.assertEqual(set(order[:3]), {'entry.py', 'sink.py', 'shared.py'})
            self.assertEqual(order[3:], ['a.py', 'b.py', 'decoy.py'])
        self.assertEqual(idx.rank('ShapeError'), ['sink.py'])
        self.assertEqual(idx.rank('truncated packet'), ['sink.py'])

    def test_reexports_receivers_async_recursion(self):
        idx = self.index({
            'src/pkg/__init__.py': b'from .client import Client',
            'src/pkg/client.py': b'''
from . import wire as w
class Client:
    async def push(self, stuff): await self._send(stuff)
    async def _send(self, body): await w.flush(body)
''',
            'src/pkg/wire.py': b'async def flush(message): await flush(message)',
            'main.py': b'''
from pkg import Client as C
async def publish(blob):
    c = C()
    await c.push(blob)
''',
        })
        self.assertEqual(idx.rank('publish(0)'), ['main.py', 'src/pkg/client.py', 'src/pkg/wire.py'])

    def test_snapshot_isolation_determinism_and_path_digest_reuse(self):
        files = {'api.py': b'import worker\ndef push(data): return worker.save(data)',
                 'worker.py': b'def save(item): return item'}
        idx = self.index(files)
        with patch.object(valueflow, '_parse', wraps=valueflow._parse) as parse:
            idx.refresh(dict(reversed(files.items())))
            self.assertEqual(parse.call_count, 0)
            self.assertEqual(idx.rank('push(1)'), ['api.py', 'worker.py'])
            files['renamed.py'] = files.pop('worker.py')
            idx.refresh(files)
            self.assertEqual(parse.call_count, 1)
            self.assertEqual(idx.rank('push(1)'), ['api.py'])
            files['api.py'] = b'import renamed\ndef push(data): renamed.save(data)'
            idx.refresh(files)
            self.assertEqual(parse.call_count, 2)
            self.assertEqual(idx.rank('push(1)'), ['api.py', 'renamed.py'])
        idx.refresh({})
        self.assertEqual(idx.rank('push(1)'), [])

    def test_inert_silent_and_bounded(self):
        files = {'not.py': b'\x00', 'syntax.py': b'def :', 'broken.py': b'\xff',
                 'x.txt': b'def alarm(): pass', 'test_alarm.py': b'def alarm(): pass',
                 'tests/a.py': b'def alarm(): pass', 'oversize.py': b'def alarm(): pass\n'+b' ' * 524288,
                 'safe.py': b'# coding: not-a-codec\nraise SystemExit\ndef alarm(): return "\\q"'}
        stream = io.StringIO()
        with warnings.catch_warnings(record=True) as caught, redirect_stderr(stream), redirect_stdout(stream):
            warnings.simplefilter('always')
            idx = self.index(files)
            self.assertEqual(idx.rank('alarm()'), ['safe.py'])
            self.assertEqual(idx.rank('unrelated'), [])
            self.assertEqual(idx.rank(''), [])
            self.assertEqual(idx.rank('?' * 8192 + 'alarm()'), [])
        self.assertFalse(caught)
        self.assertEqual(stream.getvalue(), '')

    def test_qualified_api_beats_homonym(self):
        idx = self.index({'a.py': b'class Older:\n    def move(self, x): pass',
                          'z.py': b'class Newer:\n    def move(self, x): pass'})
        self.assertEqual(idx.rank('Newer.move(1)')[0], 'z.py')
        self.assertEqual(idx.rank('Older.move(1)')[0], 'a.py')

    def test_stable_cap(self):
        files = {f'm{i}.py': b'def run(): raise OddityError()' for i in range(120)}
        self.assertEqual(self.index(files).rank('OddityError'), sorted(files)[:100])
        self.assertEqual(self.index(dict(reversed(files.items()))).rank('OddityError'), sorted(files)[:100])


if __name__ == '__main__':
    unittest.main()


class Selection(unittest.TestCase):
    def test_budget_and_oracle(self):
        from collections import Counter
        from valueflow_eval import select, tally
        paths = list('abcdefghijklmnop')
        result, options = select(paths, list('kopqrw'))
        self.assertEqual(options, list('kopqr'))
        self.assertEqual(result, list('abcdefgkop'))
        self.assertEqual(select(paths[:5], ['z'])[0],paths[:5])
        c = Counter()
        for gold in ('akp','kl','qr','hi','abcdefgrst','kopqr'):
            tally(c,set(gold),paths[:10],result,options)
        self.assertEqual((c['wins'],c['losses'],c['possible'],c['offered5']), (1,1,4,2))
