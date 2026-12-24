"""Research-only Python value-flow ranking. All source is inert input."""
import ast
from collections import ChainMap, Counter, defaultdict
from dataclasses import dataclass
from hashlib import sha256
from math import sqrt
import re
import warnings


_FUNC = (ast.FunctionDef, ast.AsyncFunctionDef)
_STOP = set('the and for this not with when are was that from self cls true false none '
            'return returns error exception value get set use using can has have but'.split())
_ID = r'[A-Za-z_]\w*'
_ENTRY = 1  # execution control, distinct from all formal input ports


def _words(text):
    text = re.sub('([a-z])([A-Z])', r'\1 \2', text[:256])
    return {s for s in re.findall('[a-z]{3,48}', text.lower()) if s not in _STOP}


def _imports(node, package, env):
    if isinstance(node, ast.Import):
        for a in node.names:
            first = a.name.partition('.')[0]
            env[a.asname or first] = a.name if a.asname else first
    elif isinstance(node, ast.ImportFrom):
        prefix = package[:max(0, len(package)+1-node.level)] if node.level else []
        for a in node.names:
            env[a.asname or a.name] = '.'.join(prefix + ([node.module] if node.module else []) + [a.name])


def _ref(node, env):
    parts = []
    for _ in range(10):
        if isinstance(node, ast.Name):
            return '.'.join([env.get(node.id, node.id), *reversed(parts)])[:512]
        if isinstance(node, ast.Attribute):
            parts.append(node.attr)
            node = node.value
        elif isinstance(node, ast.Call):
            node = node.func
        else:
            break
    return '.'.join(reversed(parts))[:512]


@dataclass(slots=True)
class _Call:
    name: str
    receiver: int
    args: tuple
    keywords: tuple
    control: int
    result: int


class _Flow:
    """One local forward pass. Dependency sets are bitsets of formal and call-result ports."""
    def __init__(self, path, owner, fn, env, package):
        self.path = path
        a = fn.args
        pos = a.posonlyargs + a.args
        params = pos + a.kwonlyargs + [n for n in (a.vararg, a.kwarg) if n]
        if len(params) > 128:
            raise OverflowError
        self.params = {n.arg: 2 << i for i, n in enumerate(params)}
        self.all_args = (2 << len(params)) - 2
        self.bound = bool(owner and pos and pos[0].arg in ('self', 'cls'))
        self.pos = tuple(self.params[n.arg] for n in pos[self.bound:])
        self.star = self.params.get(a.vararg.arg, 0) if a.vararg else 0
        self.dstar = self.params.get(a.kwarg.arg, 0) if a.kwarg else 0
        self.calls = []
        self.events = []
        self.returns = 0
        self.package = package
        self.join_budget = 32768  # total branch-map entries copied per function
        self.env = ChainMap({}, env)
        for n in params:
            self.env[n.arg] = _ref(n.annotation, env) or n.arg
        if self.bound:
            self.env[pos[0].arg] = owner
        self.block(fn.body, self.params.copy(), _ENTRY)
        del self.env, self.package, self.join_budget

    def event(self, node, deps, name=''):
        terms = set()
        if isinstance(node, ast.JoinedStr):
            for part in node.values[:8]:
                if isinstance(part, ast.Constant):
                    terms.update(_words(str(part.value)))
        elif isinstance(node, ast.Constant) and isinstance(node.value, str):
            terms = _words(node.value)
        if (name or terms) and len(self.events) < 64:
            self.events.append((deps, name.rpartition('.')[2].lower(), terms))

    def expr(self, node, values, ctrl):
        if node is None:
            return 0
        if isinstance(node, ast.Name):
            return values.get(node.id, 0)
        if isinstance(node, ast.Attribute):
            return values.get(_ref(node, {}), 0) | self.expr(node.value, values, ctrl)
        if isinstance(node, ast.Call):
            name = _ref(node.func, self.env)
            receiver = self.expr(node.func, values, ctrl)
            args = tuple(self.expr(n, values, ctrl) for n in node.args)
            kws = tuple((n.arg, self.expr(n.value, values, ctrl)) for n in node.keywords)
            if len(self.calls) >= 128 or len(args)+len(kws) > 128:
                raise OverflowError
            result = 2 << (len(self.params)+len(self.calls))
            self.calls.append(_Call(name, receiver, args, kws, ctrl, result))
            if name.rpartition('.')[2] in ('print', 'warn', 'write', 'error'):
                self.event(node.args[0] if node.args else None, ctrl | result)
            return result
        if isinstance(node, ast.NamedExpr):
            deps = self.expr(node.value, values, ctrl)
            self.bind(node.target, deps | ctrl, values)
            return deps
        if isinstance(node, (ast.Yield, ast.YieldFrom)):
            deps = self.expr(node.value, values, ctrl) | ctrl
            self.returns |= deps
            self.event(node.value, deps)
            return deps
        if isinstance(node, ast.IfExp):
            guard = self.expr(node.test, values, ctrl)
            return guard | self.expr(node.body, values, ctrl | guard) | self.expr(node.orelse, values, ctrl | guard)
        deps = 0
        for child in ast.iter_child_nodes(node):
            deps |= self.expr(child, values, ctrl | deps if isinstance(node, ast.BoolOp) else ctrl)
        return deps

    def bind(self, target, deps, values):
        if isinstance(target, (ast.Tuple, ast.List)):
            for t in target.elts:
                self.bind(t, deps, values)
        elif isinstance(target, (ast.Name, ast.Attribute)):
            values[_ref(target, {})] = deps

    def block(self, body, values, ctrl):
        for n in body:
            if isinstance(n, (ast.Import, ast.ImportFrom)):
                _imports(n, self.package, self.env)
            elif isinstance(n, (ast.Assign, ast.AnnAssign, ast.AugAssign)):
                deps = self.expr(n.value, values, ctrl) | ctrl
                if isinstance(n, ast.AugAssign):
                    deps |= self.expr(n.target, values, ctrl)
                for t in n.targets if isinstance(n, ast.Assign) else [n.target]:
                    self.bind(t, deps, values)
                    if isinstance(t, ast.Name):
                        self.env[t.id] = _ref(n.value, self.env) or t.id
            elif isinstance(n, ast.Return):
                deps = self.expr(n.value, values, ctrl) | ctrl
                self.returns |= deps
                self.event(n.value, deps)
                return True
            elif isinstance(n, (ast.Raise, ast.Assert)):
                if isinstance(n, ast.Raise):
                    msg = n.exc.args[0] if isinstance(n.exc, ast.Call) and n.exc.args else None
                    self.event(msg, ctrl | self.expr(n.exc, values, ctrl), _ref(n.exc, self.env))
                    return True
                guard = ctrl | self.expr(n.test, values, ctrl)
                self.event(n.msg, guard, 'AssertionError')
                ctrl = guard
            elif isinstance(n, (ast.If, ast.While, ast.For, ast.AsyncFor)):
                loop = isinstance(n, (ast.For, ast.AsyncFor))
                guard = ctrl | self.expr(n.iter if loop else n.test, values, ctrl)
                self.join_budget -= 2 * len(values)
                if self.join_budget < 0:
                    raise OverflowError
                left, right = values.copy(), values.copy()
                if loop:
                    self.bind(n.target, guard, left)
                ends = self.block(n.body, left, guard)
                other = self.block(n.orelse, right, guard)
                if ends and other:
                    return True
                if ends or other:
                    ctrl = guard
                values.clear()
                if not ends:
                    values.update(left)
                if not other:
                    for k, v in right.items():
                        values[k] = values.get(k, 0) | v
            elif isinstance(n, (ast.With, ast.AsyncWith)):
                for item in n.items:
                    deps = self.expr(item.context_expr, values, ctrl)
                    self.bind(item.optional_vars, deps | ctrl, values)
                self.block(n.body, values, ctrl)
            elif isinstance(n, ast.Try):
                self.block(n.body, values, ctrl)
                self.block(n.orelse, values, ctrl)
                for handler in n.handlers:
                    self.block(handler.body, values, ctrl)
                self.block(n.finalbody, values, ctrl)
            elif isinstance(n, ast.Expr):
                self.expr(n.value, values, ctrl)
        return False


def _parse(path, data):
    try:
        with warnings.catch_warnings():
            warnings.simplefilter('ignore')
            tree = ast.parse(data.decode('utf-8-sig'))  # never dispatch a source-supplied codec
    except (SyntaxError, ValueError, RecursionError, OverflowError, SystemError):
        return None
    parts = path[:-3].split('/')
    package = parts[:-1]
    module = '.'.join(package if parts[-1] == '__init__' else parts)
    env, flows = {}, {}
    for n in tree.body:
        _imports(n, package, env)
    aliases = {module+'.'+k: v for k, v in env.items()}
    scopes = [('', tree.body)]
    for n in tree.body:
        if isinstance(n, (_FUNC, ast.ClassDef)):
            env[n.name] = module+'.'+n.name
            if isinstance(n, ast.ClassDef):
                scopes.append((env[n.name], n.body))
    for owner, body in scopes:
        for fn in body:
            if isinstance(fn, _FUNC):
                try:
                    flows[(owner or module)+'.'+fn.name] = _Flow(path, owner, fn, env, package)
                except (OverflowError, RecursionError):
                    continue
    return module, aliases, flows


def _ports(call, mask, dest):
    """Bind influenced actuals to the callee signature; do not merge on the call node."""
    ports = _ENTRY if call.control & mask else 0
    if call.receiver & mask:
        ports |= 2 if dest.bound else _ENTRY
    for i, deps in enumerate(call.args):
        if deps & mask:
            ports |= dest.pos[i] if i < len(dest.pos) else dest.star or _ENTRY
    for key, deps in call.keywords:
        if deps & mask:
            ports |= dest.params.get(key, dest.dstar or _ENTRY) if key else dest.all_args or _ENTRY
    return ports


def _arguments(text):
    # Split example invocations, including partially copied ones. A comma in a
    # nested call, container or quoted string must not advance the argument slot.
    start = depth = 0
    quote = None
    for i, char in enumerate(text):
        if quote:
            if char == quote and text[i-1] != '\\':
                quote = None
        elif char in "'\"":
            quote = char
        elif char in '([{':
            depth += 1
        elif char in ')]}':
            if depth == 0:
                yield text[start:i]
                return
            depth -= 1
        elif char == ',' and depth == 0:
            yield text[start:i]
            start = i+1
    yield text[start:]


def _mentions(query):
    text = query[:8192]
    names = {s.lower() for s in re.findall(_ID, text) if s.lower() not in _STOP}
    explicit = defaultdict(set)
    for m in re.finditer(r'\b('+_ID+r')\s*\(', text):
        slots = explicit[m[1].lower()]
        for i, arg in enumerate(_arguments(text[m.end():m.end()+512])):
            keyword = re.match(r'\s*('+_ID+r')\s*=(?!=)', arg)
            if keyword:
                slots.add(keyword[1].lower())
                names.add(keyword[1].lower())
            elif arg.strip() not in ('', '...'):
                slots.add(i)
    names.update(explicit)
    qualified = {s.lower() for s in re.findall(r'\b'+_ID+r'(?:\.'+_ID+r')+', text)}
    return names, explicit, _words(text) | (names - _STOP), qualified


class Index:
    def __init__(self):
        self._cache = {}
        self.refresh({})

    def refresh(self, files: dict[str, bytes]) -> None:
        cache, roots, aliases, defs = {}, {}, {}, {}
        for path in sorted(files):
            data = files[path]
            if not path.endswith('.py') or len(data) > 512*1024 or len(path) > 512:
                continue
            parts = path[:-3].lower().split('/')
            if (any(p.strip('_') in ('test', 'tests') for p in parts) or parts[-1] == 'conftest'
                    or parts[-1].startswith('test_') or parts[-1].endswith(('_test', '_tests'))):
                continue
            key = path, sha256(data).digest()
            item = self._cache[key] if key in self._cache else _parse(path, data)
            cache[key] = item
            if not item:
                continue
            module, imports, flows = item
            aliases.update(imports)
            defs.update(flows)
            short = module
            while short:
                if roots.setdefault(short, module) != module:
                    roots[short] = None
                short = short.partition('.')[2]
        aliases.update({k: v for k, v in roots.items() if v and k != v})
        self._cache, self.defs, self.aliases = cache, defs, aliases

    def _resolve(self, name):
        for _ in range(6):
            if len(name) > 1024:
                break
            if name in self.defs:
                return name
            if name+'.__init__' in self.defs:
                return name+'.__init__'
            prefix = name
            while prefix and prefix not in self.aliases:
                prefix = prefix.rpartition('.')[0]
            if not prefix:
                break
            name = self.aliases[prefix] + name[len(prefix):]

    def rank(self, query: str, collapsed: bool = False) -> list[str]:
        names, explicit, words, qualified = _mentions(query)
        if not names:
            return []
        seeds, goals, counts = [], {}, Counter()
        for key, fn in self.defs.items():
            api = key.removesuffix('.__init__').lower()
            name = api.rpartition('.')[2]
            called = name in explicit
            named = name in names and (called or len(name) >= 3)
            ports = supplied = 0
            for param, bit in fn.params.items():
                p = param.lower()
                if called and p in explicit[name]:
                    supplied |= bit
                if p in names and len(p) >= 3:
                    ports |= bit
            if called:
                for slot in explicit[name]:
                    if isinstance(slot, int):
                        supplied |= fn.pos[slot] if slot < len(fn.pos) else fn.star
                    elif slot not in fn.params:
                        supplied |= fn.dstar
                ports = supplied or ports
            if named or ports:
                weight = (3 if called else 1.6 if named else .55) * (2 if named and ports else 1)
                # Explicit API mentions compete with homonyms; unscoped
                # parameter mentions compete with all uses of that parameter.
                if named and qualified and (api in qualified or '.'.join(api.split('.')[-2:]) in qualified):
                    weight *= 2
                    group = api
                else:
                    group = name if named else ':' + next(p.lower() for p, b in fn.params.items() if ports & b)
                seeds.append((weight, key, ports or fn.all_args | _ENTRY, group))
                counts[group] += 1
            for deps, error, terms in fn.events:
                hits = terms & words
                if (error and error in names) or hits:
                    strength = (2 if error and error in names else 0) + min(2, len(hits))
                    goals.setdefault(key, []).append((deps, strength))
        scores = Counter()
        for key, events in goals.items():
            path = self.defs[key].path
            scores[path] = max(scores[path], .25 * max(s for _, s in events))
        priority = sorted((-w / sqrt(counts[n]), k, mask) for w, k, mask, n in seeds)
        for cost, source, mask in priority[:16]:
            votes = self._search(source, mask, names, goals, collapsed)
            for path, vote in votes.items():
                scores[path] += -cost * vote
        return sorted(scores, key=lambda p: (-scores[p], p))[:100]

    def _search(self, source, mask, names, goals, collapsed):
        # Matched call/return stack: a return can only feed this particular call site.
        frontier = [(source, mask, (), (), 1.)]
        routes, near = defaultdict(dict), Counter()
        for key, mask, stack, trace, weight in frontier:
            fn = self.defs[key]
            if collapsed and mask & fn.all_args:
                mask |= fn.all_args
            trace += (fn.path,)
            near[fn.path] = max(near[fn.path], weight)
            children = []
            for call in fn.calls:
                if not (mask & (call.control | call.receiver) or any(mask & a for a in call.args)
                        or any(mask & a for _, a in call.keywords)):
                    continue
                target = self._resolve(call.name)
                if not target:
                    mask |= call.result  # unknown/external: may propagate its inputs
                elif target != key and all(target != parent for parent, _ in stack):
                    ports = _ports(call, mask, self.defs[target])
                    children.append((target, ports, stack + ((key, call.result),)))
                if target and target.endswith('.__init__'):
                    mask |= call.result
            if stack and fn.returns & mask:
                parent, result = stack[-1]
                children.insert(0, (parent, result, stack[:-1]))
            strength = max((s for deps, s in goals.get(key, ()) if deps & mask), default=0)
            if key != source and key.removesuffix('.__init__').rpartition('.')[2].lower() in names:
                strength += 2
            if strength:
                route = tuple(dict.fromkeys(trace))
                routes[key][route] = max(routes[key].get(route, 0), strength * weight)
            if len(trace) < 9 and len(frontier) < 256:
                step = .84 * weight / sqrt(1 + .2 * max(0, len(children)-1))
                for child, ports, context in children[:min(32, 256-len(frontier))]:
                    frontier.append((child, ports, context, trace, step))
        # Necessity proxy: fraction of route mass lost by removing a file, per endpoint.
        # Deduplicate within each route and cap each endpoint at its strongest path.
        for paths in routes.values():
            scale = max(paths.values()) / sum(paths.values())
            for route, mass in paths.items():
                for path in route:
                    near[path] += scale * mass
        return near
