"""Issue-conditioned reverse contract footprints. No subject imports or execution."""
import ast
import hashlib
import re
import warnings
from collections import defaultdict
from typing import NamedTuple


class API(NamedTuple):
    owner: str
    name: str
    positional: tuple
    optional: frozenset
    params: frozenset
    tuple_result: bool
    raises: frozenset


class Site(NamedTuple):
    target: str
    imported: bool
    count: int
    keywords: frozenset
    spreads: bool
    uses: frozenset
    catches: frozenset


def _name(node):
    attrs = []
    while isinstance(node, ast.Attribute):
        attrs.append(node.attr)
        node = node.value
    if isinstance(node, ast.Name):
        attrs.append(node.id)
    return '.'.join(reversed(attrs))


def _module(path):
    return path[:-3].replace('/', '.').removesuffix('.__init__')


def _signature(fn, owner):
    args = fn.args
    pos = [a.arg for a in args.posonlyargs + args.args]
    optional = set(pos[len(pos) - len(args.defaults):])
    optional.update(a.arg for a, default in zip(args.kwonlyargs, args.kw_defaults)
                    if default is not None)
    if owner and pos and not any(_name(d) == 'staticmethod' for d in fn.decorator_list):
        pos.pop(0)
    name = fn.name
    if owner and name == '__init__':
        name, owner = owner, ''
    params = set(pos).union(a.arg for a in args.kwonlyargs)
    raised = set()
    tuple_result = False
    stack = list(fn.body)
    while stack:
        node = stack.pop()
        if isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef, ast.Lambda, ast.ClassDef)):
            continue
        stack.extend(ast.iter_child_nodes(node))
        if isinstance(node, ast.Return) and isinstance(node.value, ast.Tuple):
            tuple_result = True
        if isinstance(node, ast.Raise) and node.exc:
            exc = node.exc.func if isinstance(node.exc, ast.Call) else node.exc
            raised.add(_name(exc).split('.')[-1].lower())
    return API(owner, name, tuple(pos), frozenset(optional & params),
               frozenset(params), tuple_result, frozenset(raised - {''}))


def _use(node, parent):
    p = parent.get(node)
    if isinstance(p, (ast.Assign, ast.AnnAssign)):
        targets = p.targets if isinstance(p, ast.Assign) else [p.target]
        if any(isinstance(t, (ast.Tuple, ast.List)) for t in targets):
            return 'unpack'
        return 'store'
    if isinstance(p, ast.Expr):
        return 'ignore'
    if isinstance(p, ast.Subscript):
        return 'index'
    if isinstance(p, ast.Attribute):
        return '.' + p.attr.lower()
    if isinstance(p, (ast.For, ast.AsyncFor, ast.comprehension)) and p.iter is node:
        return 'iterate'
    if isinstance(p, (ast.If, ast.While, ast.IfExp, ast.Assert, ast.BoolOp, ast.UnaryOp)):
        return 'truth'
    if isinstance(p, ast.Compare):
        return 'compare'
    if isinstance(p, ast.Return):
        return 'forward'
    return 'consume'


def _parse(path, data):
    with warnings.catch_warnings():
        warnings.simplefilter('ignore', SyntaxWarning)
        tree = ast.parse(data.decode('utf-8-sig'))
    parent = {child: n for n in ast.walk(tree) for child in ast.iter_child_nodes(n)}
    imports, apis, sites = {}, [], []
    package = path.split('/')[:-1]
    for n in tree.body:
        if isinstance(n, ast.Import):
            for a in n.names:
                root = a.name.split('.')[0]
                imports[a.asname or root] = a.name if a.asname else root
        elif isinstance(n, ast.ImportFrom):
            base = package[:len(package) + 1 - n.level] if n.level else []
            for a in n.names:
                imports[a.asname or a.name] = '.'.join(filter(None, (*base, n.module, a.name)))
        elif isinstance(n, (ast.FunctionDef, ast.AsyncFunctionDef)):
            apis.append(_signature(n, ''))
        elif isinstance(n, ast.ClassDef):
            for fn in n.body:
                if isinstance(fn, (ast.FunctionDef, ast.AsyncFunctionDef)):
                    apis.append(_signature(fn, n.name))

    def scope(node):
        while node in parent:
            node = parent[node]
            if isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef, ast.ClassDef, ast.Lambda)):
                break
        return node

    # Keep one local binding only when a simple assignment is unambiguous.
    reads = defaultdict(set)
    writes = defaultdict(list)
    for n in parent:
        if isinstance(n, ast.Name):
            key = scope(n), n.id
            if isinstance(n.ctx, ast.Load):
                reads[key].add(_use(n, parent))
            else:
                writes[key].append(parent[n])

    def expand(s):
        head, sep, tail = s.partition('.')
        return imports.get(head, head) + sep + tail, head in imports

    for n in parent:
        if not isinstance(n, ast.Call) or not isinstance(n.func, (ast.Name, ast.Attribute)):
            continue
        target = _name(n.func)
        if isinstance(n.func, ast.Attribute):
            obj = n.func.value
            if isinstance(obj, ast.Name):
                defs = writes.get((scope(n), obj.id), ())
                if len(defs) == 1 and isinstance(defs[0], (ast.Assign, ast.AnnAssign)):
                    obj = defs[0].value
            if isinstance(obj, ast.Call) and _name(obj.func):
                target = _name(obj.func) + '.' + n.func.attr
        target, imported = expand(target)
        result = parent[n] if isinstance(parent[n], ast.Await) else n
        p = parent[result]
        uses = {_use(result, parent)}
        if 'store' in uses and p.value is result:
            for t in p.targets if isinstance(p, ast.Assign) else [p.target]:
                if isinstance(t, ast.Name):
                    key = scope(t), t.id
                    if len(writes[key]) == 1:
                        uses.update(reads[key])
        catches = set()
        child = n
        while child in parent:
            outer = parent[child]
            if isinstance(outer, (ast.FunctionDef, ast.AsyncFunctionDef, ast.Lambda)):
                break
            if isinstance(outer, (ast.Try, ast.TryStar)) and child in outer.body:
                for handler in outer.handlers:
                    typ = handler.type
                    for e in typ.elts if isinstance(typ, ast.Tuple) else [typ]:
                        catches.add(_name(e).split('.')[-1].lower() or '*')
            child = outer
        kw = frozenset(k.arg for k in n.keywords if k.arg)
        spread = len(kw) != len(n.keywords) or any(isinstance(a, ast.Starred) for a in n.args)
        sites.append(Site(target, imported, len(n.args), kw, spread,
                          frozenset(uses), frozenset(catches)))
    return apis, sites


def _confidence(module, api, site, multiplicity):
    qualified = '.'.join(filter(None, (api.owner, api.name)))
    target = site.target
    if site.imported:
        if ('.' + module + '.' + qualified).endswith('.' + target):
            return 1.0
        # Possible re-export from a package on this module's import path.
        prefix = target.removesuffix('.' + qualified)
        if prefix != target and ('.' + prefix + '.') in ('.' + module + '.'):
            return .68
        if api.owner and target.endswith('.' + api.name) and not target.endswith('.' + qualified):
            return .14 / multiplicity
        return 0
    if api.owner and ('.' + target).endswith('.' + qualified):
        return .72
    if not api.owner and '.' in target:
        return .11 / multiplicity
    return (.32 if api.owner else .42) / multiplicity ** .5


def _obligations(api, words, errors):
    named = {p for p in api.params if p.lower() in words}
    if named:
        if 'keyword_only' in words:
            yield 'positional', named
        elif words & {'required', 'mandatory', 'default', 'missing', 'omitted', 'require'}:
            yield 'missing', named
        elif words & {'rename', 'renamed', 'renaming', 'keyword'}:
            yield 'keyword', named
        else:
            yield 'supplied', named
    elif api.optional and 'default' in words:
        yield 'missing', api.optional
    if words & {'returns', 'return', 'result', 'output', 'returned', 'returning',
                'tuple', 'iterator', 'unpack', 'yield', 'yields', 'boolean', 'shape'}:
        yield 'result', words
    if errors or words & {'raise', 'raises', 'raised', 'catch', 'exception', 'exceptions'}:
        yield 'catch', errors | api.raises


def _fit(kind, names, api, site):
    if kind == 'result':
        u = site.uses
        if u == {'ignore'}:
            return .05
        tuple_like = names & {'tuple', 'shape', 'unpack'} or (
            api.tuple_result and not names & {'boolean', 'none', 'iterator'})
        if tuple_like and u & {'unpack', 'index'}:
            return 1
        if names & {'yield', 'yields', 'iterator'} and u & {'iterate', 'index'}:
            return 1
        if names & {'boolean', 'none'} and u & {'truth', 'compare'}:
            return 1
        if any(x[1:] in names for x in u if x.startswith('.')):
            return 1
        return .75 if u - {'store', 'forward', 'ignore'} else .42
    if kind == 'catch':
        if names & site.catches:
            return 1
        return .48 if site.catches else .13
    bound = site.keywords.union(api.positional[:site.count])
    if kind == 'missing':
        matches = names - bound
    elif kind == 'positional':
        matches = names.intersection(api.positional[:site.count])
    elif kind == 'keyword':
        matches = names & site.keywords
    else:
        matches = names & bound
    if site.spreads and not names & site.keywords:
        return .45
    return 1 if matches else .08


class Index:
    def __init__(self):
        self._cache = {}
        self.refresh({})

    def refresh(self, files):
        cache, definitions = {}, {}
        callers, owners = defaultdict(list), defaultdict(set)
        for path, data in files.items():
            if not path.endswith('.py') or len(path) > 512 or len(data) > 524288:
                continue
            key = path, hashlib.sha256(data).digest()
            summary = self._cache.get(key)
            if summary is None:
                try:
                    summary = _parse(path, data)
                except (ValueError, SyntaxError, RecursionError, OverflowError):
                    summary = ([], [])
            cache[key] = summary
            definitions[path] = summary[0]
            for api in summary[0]:
                owners[api.name].add(path)
            for site in summary[1]:
                callers[site.target.split('.')[-1]].append((path, site))
        self._cache, self._defs, self._callers, self._owners = cache, definitions, callers, owners

    def rank(self, query, seeds, collapsed=False):
        seeds = list(dict.fromkeys(seeds))[:5]
        words = set(re.findall(r'[a-z_][a-z_0-9]*', query[:8192].lower()))
        if re.search(r'\bkeyword[ -]only\b', query[:8192], re.I):
            words.add('keyword_only')
        errors = {w for w in words if w.endswith(('error', 'exception'))}
        scores = defaultdict(dict)
        for i, seed in enumerate(seeds):
            module = _module(seed)
            for api in self._defs.get(seed, ()):
                if api.name not in self._callers:
                    continue
                obligations = list(_obligations(api, words, errors))
                relevance = 1 + 4 * (api.name.lower() in words) + (api.owner.lower() in words)
                relevance += 2 * any(p.lower() in words for p in api.params)
                relevance += bool(api.raises & words)
                weight = relevance / (1 + .18 * i)
                key = seed, api.owner, api.name
                multiplicity = len(self._owners[api.name])
                for path, site in self._callers[api.name]:
                    if path in seeds:
                        continue
                    conf = _confidence(module, api, site, multiplicity)
                    if not conf:
                        continue
                    fit = 1 if collapsed or not obligations else max(
                        _fit(k, names, api, site) for k, names in obligations)
                    scores[path][key] = max(scores[path].get(key, 0), weight * conf * fit)

        def order(path):
            best, *others = sorted(scores[path].values(), reverse=True)
            return -(best + .18 * sum(others[:3])), path

        return sorted(scores, key=order)[:100]
