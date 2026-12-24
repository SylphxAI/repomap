"""Research only: retrieve test behaviors and project their static call slices."""
import ast
from collections import Counter, defaultdict
from hashlib import sha256
from math import log, sqrt
import re
import warnings

import intent


_FUNC = (ast.FunctionDef, ast.AsyncFunctionDef)
_SETUP = {'__init__', 'setUp', 'setUpClass', 'setup_method', 'setup_class'}
_TEST = re.compile(r'test(?:_|[A-Z]|$)')
_STOP = set('test tests self cls assert true false none the for and with from this that are not when'.split())
_previous = {}


def _imports(node, package, env):
    if isinstance(node, ast.Import):
        for a in node.names:
            first = a.name.split('.')[0]
            env[a.asname or first] = a.name if a.asname else first
    elif isinstance(node, ast.ImportFrom):
        root = package[:len(package)+1-node.level] if node.level else []
        for a in node.names:
            env[a.asname or a.name] = '.'.join(root + ([node.module] if node.module else []) + [a.name])


def _ref(node, env):
    # Approximate constructed receivers (including C().method()) by the callee.
    attrs = []
    for _ in range(10):
        if isinstance(node, ast.Name):
            name = env.get(node.id)
            for attr in reversed(attrs):
                if not name:
                    break
                name += '.' + attr
                name = env.get(name, name)
            return name
        if isinstance(node, ast.Call):
            node = node.func
        elif isinstance(node, ast.Attribute):
            attrs.append(node.attr)
            node = node.value
        else:
            break


def _parse(path, data):
    try:
        with warnings.catch_warnings():
            warnings.simplefilter('ignore')
            tree = ast.parse(data.decode('utf-8-sig'))  # never honor a supplied codec
    except (SyntaxError, ValueError, RecursionError, OverflowError, SystemError):
        return None
    parts = path[:-3].split('/')
    package = parts[:-1]
    module = '.'.join(package if parts[-1] == '__init__' else parts)
    env, edges, tests = {}, {}, []
    scopes = [('', tree.body)]
    for node in tree.body:
        _imports(node, package, env)
        if isinstance(node, ast.ClassDef):
            scopes.append((node.name, node.body))
            edges[module + '.' + node.name] = ()
    aliases = {module + '.' + key: value for key, value in env.items()}
    for node in tree.body:
        if isinstance(node, (_FUNC, ast.ClassDef)):
            env[node.name] = module + '.' + node.name
    for cls, body in scopes:
        owner = module + '.' + cls if cls else module
        shared = dict(env)
        if cls:
            shared.update(self=owner, cls=owner)
        funcs = [f for f in body if isinstance(f, _FUNC)]
        for fn in sorted(funcs, key=lambda f: f.name not in _SETUP):
            key = owner + '.' + fn.name
            test = _TEST.match(fn.name)
            local, calls, text = shared.copy(), [], []
            args = [a.arg for a in fn.args.args + fn.args.kwonlyargs if a.arg not in ('self', 'cls')]
            for node in ast.walk(fn):
                kind = type(node)
                if kind is ast.Call:
                    calls.append(node.func)
                elif kind in (ast.Import, ast.ImportFrom):
                    _imports(node, package, local)
                elif kind in (ast.Assign, ast.AnnAssign):
                    value = _ref(node.value, local)
                    for target in node.targets if kind is ast.Assign else [node.target]:
                        if isinstance(target, ast.Name):
                            local[target.id] = value
                        elif isinstance(target, ast.Attribute) and isinstance(target.value, ast.Name):
                            if target.value.id in ('self', 'cls'):
                                field = owner + '.' + target.attr
                                local[field] = value
                                if fn.name in _SETUP:
                                    shared[field] = value
                if test and len(text) < 400:
                    if kind is ast.Name:
                        text.append(node.id)
                    elif kind is ast.Attribute:
                        text.append(node.attr)
                    elif kind is ast.keyword and node.arg:
                        text.append(node.arg)
                    elif kind is ast.Constant and isinstance(node.value, str):
                        text.append(node.value[:256])
            edges[key] = tuple(dict.fromkeys(r for c in calls if (r := _ref(c, local))))[:64]
            if fn.name == '__init__' and cls:
                edges[owner] = edges[key]
            if test:
                title = intent.words(cls + ' ' + fn.name) - _STOP
                terms = title | (intent.words(' '.join(args + text)) - _STOP)
                tests.append((key, (path, cls, tuple(sorted(args))), title, terms))
    return module, aliases, edges, tests


def _resolve(name, nodes, aliases):
    # Longest-prefix rewrite for source roots, package re-exports and aliases.
    for _ in range(5):
        if name in nodes:
            return name
        prefix = name
        while prefix and prefix not in aliases:
            prefix = prefix.rpartition('.')[0]
        if not prefix:
            break
        name = aliases[prefix] + name[len(prefix):]


def build(files: dict[str, bytes]):
    global _previous
    # Adjacent snapshots often share files. Reuse syntax summaries only, never
    # resolved edges, paths absent from this tree, or previous query statistics.
    cache, aliases, roots, nodes, paths, tests = {}, {}, {}, {}, {}, []
    for path in sorted(files):
        data = files[path]
        if not path.endswith('.py') or len(data) > 512 * 1024:
            continue
        fingerprint = (path, sha256(data).digest())
        summary = _previous[fingerprint] if fingerprint in _previous else _parse(path, data)
        cache[fingerprint] = summary
        if not summary:
            continue
        module, imports, edges, docs = summary
        short = module
        while short:
            if roots.setdefault(short, module) != module:
                roots[short] = None
            short = short.partition('.')[2]
        aliases.update(imports)
        nodes.update(edges)
        tests.extend(docs)
        parts = path[:-3].lower().split('/')
        stem = parts[-1]
        if not (docs or any(p.strip('_') in ('test', 'tests') for p in parts)
                or stem.startswith('test_') or stem.endswith(('_test', '_tests')) or stem == 'conftest'):
            paths.update(dict.fromkeys(edges, path))
    _previous = cache
    aliases.update({k: v for k, v in roots.items() if v and k != v})
    graph, docs, df, common, peers, sizes = {}, [], Counter(), Counter(), defaultdict(Counter), Counter()
    for key, group, title, terms in tests:
        frontier, seen, covered = [key], {key}, {}
        for depth in range(4):
            following = []
            for symbol in frontier:
                if symbol not in graph:
                    graph[symbol] = [r for c in nodes[symbol] if (r := _resolve(c, nodes, aliases))]
                for target in graph[symbol]:
                    if target in seen or len(seen) >= 96:
                        continue
                    seen.add(target)
                    following.append(target)
                    if target in paths:
                        covered.setdefault(paths[target], .72 ** depth)
            frontier = following
        if covered:
            docs.append((title, terms, group, covered))
            df.update(terms)
            common.update(covered.keys())
            peers[group].update(covered.keys())
            sizes[group] += 1
    idf = {k: log((len(docs)+1)/(v+.5)) for k, v in df.items()}
    return docs, idf, common, peers, sizes


def predict(index, query: str) -> list[str]:
    docs, idf, common, peers, sizes = index
    query = query[:4096]
    heading = intent.words(query.partition('\n')[0])
    words = intent.words(query)
    ranked = []
    for i, (title, terms, _, _) in enumerate(docs):
        hits = sorted(words & terms)
        if hits:
            score = sum(idf[w] * (2 if w in title else 1) * (1 if w in heading else .4) for w in hits)
            ranked.append((score / sqrt(12 + len(terms)), i))
    votes = Counter()
    for score, i in sorted(ranked, reverse=True)[:32]:
        _, _, group, covered = docs[i]
        for path, weight in covered.items():
            # Leave this test out of both controls. Keep a little evidence even
            # if every sibling exercises the same implementation.
            shared = (peers[group][path]-1) / max(1, sizes[group]-1)
            global_rate = (common[path]-1) / max(1, len(docs)-1)
            votes[path] += score**2 * weight * (1-.85*shared) * (1-.85*global_rate)
    return sorted(votes, key=lambda p: (-votes[p], p))[:100]


def combine(base: list[str], past: list[str]) -> list[str]:
    return intent.combine(base, past)
