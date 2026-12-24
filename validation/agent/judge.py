"""Interpret a tiny integer language, never run proposed code or open proposed paths."""
import ast
import itertools
import operator
import re
from issues import CASES

OPS = {ast.Add: operator.add, ast.Sub: operator.sub, ast.Mult: operator.mul,
       ast.FloorDiv: operator.floordiv, ast.Mod: operator.mod}
CMP = {ast.Eq: operator.eq, ast.NotEq: operator.ne, ast.Lt: operator.lt,
       ast.LtE: operator.le, ast.Gt: operator.gt, ast.GtE: operator.ge}


def value(node, env):
    def sub(n):
        return value(n, env)
    if isinstance(node, ast.Name):
        v = env[node.id]
    elif isinstance(node, ast.Constant):
        v = node.value
    elif isinstance(node, ast.BinOp):
        v = OPS[type(node.op)](sub(node.left), sub(node.right))
    elif isinstance(node, ast.UnaryOp) and isinstance(node.op, ast.USub):
        v = -sub(node.operand)
    elif isinstance(node, ast.Compare):
        vals = [sub(n) for n in [node.left, *node.comparators]]
        v = all([CMP[type(op)](a, b) for op, a, b in zip(node.ops, vals, vals[1:])])
    elif isinstance(node, ast.BoolOp):
        flags = [sub(n) for n in node.values]
        if any(type(f) is not bool for f in flags):
            raise ValueError
        v = (all if isinstance(node.op, ast.And) else any)(flags)
    elif isinstance(node, ast.Call) and isinstance(node.func, ast.Name) and not node.keywords and len(node.args) == 2:
        v = {'min': min, 'max': max}[node.func.id](*map(sub, node.args))
    else:
        raise ValueError
    if type(v) not in (int, bool) or abs(v) > 10**9:
        raise ValueError
    return v


def judge(ticket, answer, seen):
    m = re.fullmatch(r'(unit\d\d\.py)\s*:\s*(?:return\s+)?([^\n]{1,180})', answer.strip())
    if not m:
        return 'format'
    if m[1] != ticket['target']:
        return 'wrong file'
    if m[1] not in seen:
        return 'unseen file'
    api, _, arguments, _, oracle, _ = CASES[ticket['id']]
    names = arguments.split(', ')
    samples = list(range(24))
    if api != 'TrackClock.next_slot':
        samples += [24, 49, 50, 51, 99, 100, 101, 114, 127, 501, 999, 1000, 1001]
    try:
        tree = ast.parse(m[2], mode='eval').body
        if len(list(ast.walk(tree))) > 50:
            return 'complexity'
        for args in itertools.product(samples, repeat=len(names)):
            v = value(tree, dict(zip(names, args)))
            expected = oracle(*args)
            if type(v) is not type(expected) or v != expected:
                return 'hidden test'
    except (SyntaxError, ValueError, ArithmeticError, TypeError, KeyError, RecursionError):
        return 'invalid expression'
    return 'pass'
