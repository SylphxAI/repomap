import unittest
from unittest.mock import patch

from contracts import Index


class ContractTests(unittest.TestCase):
    def setUp(self):
        self.idx = Index()
        self.seed = ['pkg/api.py']

    def load(self, callers, source='def find(key, mode=None, *, limit=2): return key, mode'):
        files = {self.seed[0]: source.encode()}
        files.update({name + '.py': ('from pkg.api import find\n' + body).encode()
                      for name, body in callers.items()})
        self.idx.refresh(files)

    def both(self, query, expected):
        result = self.idx.rank(query, self.seed)
        self.assertEqual(result, expected)
        with patch('contracts._fit', side_effect=AssertionError('control used site obligations')):
            self.assertEqual(self.idx.rank(query, self.seed, collapsed=True), sorted(expected))

    def test_change_direction_reverses_ranking(self):
        self.load({'a': 'find(1, 2)', 'b': 'find(1)', 'c': 'find(1, mode=3)', 'd': 'find(*xs)'})
        self.both('make mode required', ['b.py', 'd.py', 'a.py', 'c.py'])
        self.both('rename mode to style', ['c.py', 'd.py', 'a.py', 'b.py'])
        self.both('deprecate mode', ['a.py', 'c.py', 'd.py', 'b.py'])
        self.both('find', ['a.py', 'b.py', 'c.py', 'd.py'])

    def test_move_to_keyword_only(self):
        self.load({'a': 'find(1, mode=2)', 'b': 'find(1, 2)'})
        self.both('make mode keyword-only', ['b.py', 'a.py'])

    def test_async_tuple_contract(self):
        self.load({'a': 'async def f(): await find(1)',
                   'b': 'async def g(): print(await find(2))',
                   'c': 'async def h(): x, y = await find(3)'},
                  'async def find(key): return key, True')
        self.both('change return value', ['c.py', 'b.py', 'a.py'])

    def test_keyword_only(self):
        self.load({'a': 'find(1, 2, limit=1)', 'b': 'find(1, 2)'})
        self.both('change default limit', ['b.py', 'a.py'])

    def test_shape_and_local_uses(self):
        self.load({'a': 'find(1)', 'b': 'if find(2): pass', 'c': 'pair = find(3)\nx, y = pair',
                   'd': 'x, y = find(4)', 'e': 'find(1)[1]'})
        self.both('change tuple shape', ['c.py', 'd.py', 'e.py', 'b.py', 'a.py'])
        self.both('returns None', ['b.py', 'c.py', 'd.py', 'e.py', 'a.py'])

    def test_exception_contract(self):
        self.load({'a': 'find(1)', 'b': 'try: find(2)\nexcept Exception: pass',
                   'c': 'try: find(3)\nexcept (LookupError, ValueError): pass'},
                  'def find(key): raise LookupError(key)')
        self.both('find should raise KeyError instead', ['c.py', 'b.py', 'a.py'])

    def test_constructor_and_method(self):
        self.idx.refresh({'pkg/api.py': b'class DB:\n def __init__(self, path=None): pass\n def find(self, key, mode=None): pass',
                          'a.py': b'import pkg.api as m\nm.DB().find(1)',
                          'z.py': b'from pkg.api import DB as C\ndb = C(path=1)\ndb.find(1, 2)'})
        self.both('deprecate DB.find mode', ['z.py', 'a.py'])
        self.both('rename DB path', ['z.py', 'a.py'])

    def test_alias_and_homonym(self):
        self.idx.refresh({'pkg/api.py': b'def find(): pass',
                          'other.py': b'from unrelated import find\nfind()',
                          'a.py': b'obj.find()',
                          'pkg/tests.py': b'from .api import find as lookup\nlookup()'})
        self.assertEqual(self.idx.rank('find', self.seed), ['pkg/tests.py', 'a.py'])

    def test_refresh_replaces_tree_and_skips_bad_sources(self):
        files = {'pkg/api.py': b'def find(): pass', 'a.py': b'find()\nraise SystemExit',
                 'b.py': b'find()\xff', 'c.py': b'find()\n(', 'd.txt': b'find()',
                 'e.py': b'find()' + b' ' * 524288}
        self.idx.refresh(files)
        self.assertEqual(self.idx.rank('find', self.seed), ['a.py'])
        files['a.py'] = b'other()'
        self.idx.refresh(files)
        self.assertEqual(self.idx.rank('find', self.seed), [])
        self.idx.refresh({})
        self.assertEqual(self.idx.rank('find', self.seed), [])

    def test_distinct_seed_exclusion_and_cap(self):
        paths = [f'{n:03}.py' for n in range(110)]
        files = {p: b'find()\nfind()' for p in reversed(paths)}
        files['pkg/api.py'] = b'def find(): pass'
        self.idx.refresh(files)
        seeds = paths[:4] * 2 + self.seed
        self.assertEqual(self.idx.rank('find', seeds), paths[4:104])
        self.assertEqual(self.idx.rank('find', []), [])


if __name__ == '__main__':
    unittest.main()
