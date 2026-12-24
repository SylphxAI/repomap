"""CPython release pairs. Read verified regular members as data only."""
import ast
import hashlib
import itertools
import operator
import re
import tarfile
from pathlib import Path

ARCHIVES = {
    '3.12.0': '795c34f44df45a0e9b9710c8c71c15c671871524cd412ca14def212e8ccb155d',
    '3.12.12': 'fb85a13414b028c49ba18bbd523c2d055a30b56b18b92ce454ea2c51edc656c4',
}


def corpus(version):
    path = Path('.local', version + '.xz')
    if hashlib.sha256(path.read_bytes()).hexdigest() != ARCHIVES[version]:
        raise ValueError('bad source digest')
    files = {}
    with tarfile.open(path, 'r|xz') as archive:
        for item in archive:
            name = item.name.removeprefix('Python-' + version + '/Lib/')
            if (item.isfile() and 'test' not in name and
                    re.fullmatch(r'(?:[a-z0-9_]+/)?[a-z0-9_]+\.py', name)):
                files[name] = archive.extractfile(item).read().decode('utf8')
    return files


def cases():
    # Path, old coordinate, observed fixed statement, issue, (state, oracle) rows.
    yield ('logging/handlers.py', 302, 'if r <= 0:',
           'TimedRotatingFileHandler.computeRollover can schedule a log rotation for right now when the configured time exactly matches the current second. Schedule the next occurrence instead.',
           [(dict(r=r), r < 1) for r in (-86399, -3600, -2, -1, 0, 1, 2, 3600, 86400)])
    yield ('http/client.py', 468, 'if amt is not None and amt >= 0:',
           'HTTPResponse.read with a negative size on a non-chunked response should follow the unbounded read path like an omitted size, without breaking zero-length reads.',
           [(dict(amt=n), n in (0, 1, 99, 65535)) for n in (None, -8192, -2, -1, 0, 1, 99, 65535)])
    yield ('tkinter/__init__.py', 2133, 'if default is not None:',
           'Tk wm_iconbitmap does not forward an explicitly empty default icon to the window manager. Only omission should use the bitmap fallback.',
           [(dict(default=x), x is not None) for x in (None, '', 'icon.ico', 'x')])
    yield ('socket.py', 385, 'blocksize = min(count - total_sent, blocksize)',
           'socket.sendfile with a large count on the os.sendfile path loses its per-call block limit. Respect both the existing limit and what remains to be sent.',
           [(dict(count=n, total_sent=t, blocksize=b), n-t if n-t < b else b)
            for b in (8192, 2**30) for n in (b, b+1, 2*b+7) for t in (0, 1, b-1, n-1, n)])
    yield ('zipfile/__init__.py', 318, 'maxCommentStart = max(filesize - ZIP_MAX_COMMENT - sizeEndCentDir, 0)',
           'When locating the ZIP end of central directory with comments, the backwards search starts one byte too early on large archives. Respect the format comment limit and file start.',
           [(dict(filesize=n, sizeEndCentDir=22, ZIP_MAX_COMMENT=65535), 0 if n <= 65557 else n-65557)
            for n in (22, 23, 100, 65556, 65557, 65558, 65559, 1000000, 2**32)])
    yield ('zoneinfo/_zoneinfo.py', 743, 'if h > 24:',
           'zoneinfo TZ delta parsing rejects legal offsets in the 24th hour. Validate the hour component against the inclusive 0 through 24 range regardless of minutes or seconds.',
           [(dict(h=h, m=m, s=s, total=3600*h+60*m+s), h not in range(25))
            for h,m,s in itertools.product((0,1,22,23,24,25,26,99),(0,1,59),(0,1,59))])
    yield ('html/parser.py', 180, 'elif (i + 1) < n or end:',
           'HTMLParser.goahead drops a lone trailing less-than sign when finalizing input. Emit it as data on close but wait if another chunk could arrive.',
           [(dict(i=i, n=i+left, end=end), not (left == 1 and not end))
            for i,left,end in itertools.product((0,1,42),(1,2,7),(False, True))])
    yield ('argparse.py', 2344, 'elif self.allow_abbrev and option_string.startswith(option_prefix):',
           'ArgumentParser still expands abbreviated multi-character single-dash options with allow_abbrev disabled. Keep prefix matches when enabled and preserve the separate short-option case.',
           [({'self.allow_abbrev': flag, 'option_string': option, 'option_prefix': prefix},
             flag and option[:len(prefix)] == prefix)
            for flag,option,prefix in itertools.product((False, True), ('-abc','-abcd','-ax','-xxx'), ('-ab','-abc','-xy'))])


CASES = list(cases())
OPS = {ast.Add: operator.add, ast.Sub: operator.sub, ast.Mult: operator.mul,
       ast.Lt: operator.lt, ast.LtE: operator.le, ast.Gt: operator.gt,
       ast.GtE: operator.ge, ast.Eq: operator.eq, ast.NotEq: operator.ne,
       ast.Is: operator.is_, ast.IsNot: operator.is_not}


def parse(expr, keys):
    if len(expr) > 180 or not re.fullmatch(r'[A-Za-z0-9_., +*<>=!()\-]+', expr):
        raise ValueError
    # Disallow both tuple shorthand and keyword constructs that cannot be
    # substituted verbatim into a single expression slot.
    tree = ast.parse(expr, mode='eval').body
    nodes = list(ast.walk(tree))
    if len(nodes) > 50:
        raise ValueError
    # Validate all branches before applying short-circuit semantics.
    calls = {id(n.func) for n in nodes if isinstance(n, ast.Call)}
    attrs = {id(n.value) for n in nodes if isinstance(n, ast.Attribute)}
    for node in nodes:
        if isinstance(node, ast.Name):
            if node.id not in keys and id(node) not in calls | attrs:
                raise ValueError
        elif isinstance(node, ast.Constant):
            if node.value is not None and (type(node.value) not in (int,bool) or abs(node.value)>2**40):
                raise ValueError
        elif isinstance(node, ast.Attribute):
            if ast.unparse(node) not in keys and not (
                    ast.unparse(node) == 'option_string.startswith' and 'option_string' in keys and id(node) in calls):
                raise ValueError
        elif isinstance(node, ast.Call):
            if node.keywords or (ast.unparse(node.func),len(node.args)) not in (
                    ('min',2), ('max',2), ('option_string.startswith',1)):
                raise ValueError
        elif isinstance(node, ast.Compare):
            if any(isinstance(op, (ast.Is,ast.IsNot)) and ast.unparse(rhs) != 'None'
                   for op, rhs in zip(node.ops,node.comparators)):
                raise ValueError
        elif not isinstance(node, (ast.BoolOp, ast.UnaryOp, ast.BinOp, ast.And, ast.Or,
                                   ast.Not, ast.USub, ast.Load, ast.LShift, *OPS)):
            raise ValueError
    return tree


def value(node, env):
    def sub(n):
        return value(n, env)
    if isinstance(node, ast.Constant):
        return node.value
    if isinstance(node, (ast.Name, ast.Attribute)):
        return env[ast.unparse(node)]
    if isinstance(node, ast.BoolOp):
        for term in node.values:
            v = sub(term)
            if bool(v) == isinstance(node.op, ast.Or):
                break
        return v
    if isinstance(node, ast.Compare):
        a = sub(node.left)
        for op, right in zip(node.ops, node.comparators):
            b = sub(right)
            if not OPS[type(op)](a,b):
                return False
            a = b
        return True
    if isinstance(node, ast.Call):
        if isinstance(node.func, ast.Attribute):
            return env['option_string'].startswith(sub(node.args[0]))
        return {'min':min, 'max':max}[node.func.id](*map(sub,node.args))
    if isinstance(node, ast.UnaryOp):
        return not sub(node.operand) if isinstance(node.op, ast.Not) else -sub(node.operand)
    a,b = sub(node.left), sub(node.right)
    if isinstance(node.op,ast.LShift) and (a,b) == (1,16):
        return 65536
    if type(a) is not int or type(b) is not int or max(abs(a),abs(b)) > 2**48:
        raise ValueError
    return OPS[type(node.op)](a,b)


def grade(case, answer, seen):
    path, line, fixed, _, rows = case
    m = re.fullmatch(r'([a-z0-9_/]+\.py):(\d{1,5}): *([^\n]{1,210})', answer.strip())
    if not m:
        return 'format'
    if (m[1],int(m[2])) != (path,line):
        return 'location'
    if not seen:
        return 'unseen'
    cond = fixed.endswith(':')
    shell = fixed.split()[0] + (r' +(.+):' if cond else r' *= *(.+)')
    stmt = re.fullmatch(shell,m[3])
    if not stmt:
        return 'statement'
    try:
        tree = parse(stmt[1].strip(), set(rows[0][0]))
        for env, expected in rows:
            got = value(tree,env)
            if cond:
                got = bool(got)
            if type(got) is not type(expected) or got != expected:
                return 'regression'
    except (ValueError, KeyError, TypeError, SyntaxError, RecursionError, ArithmeticError):
        return 'invalid'
    return 'pass'


def check():
    before, after = map(corpus, ARCHIVES)
    after_lines = [311,475,2153,386,335,763,231,2398]
    for case, new_n in zip(CASES, after_lines, strict=True):
        path,n,fixed,_,rows = case
        old = before[path].split('\n')[n-1].strip()
        prefix = f'{path}:{n}: '
        if (fixed != after[path].split('\n')[new_n-1].strip() or
                grade(case,prefix+old,True) != 'regression' or
                grade(case,prefix+fixed,True) != 'pass' or
                grade(case,prefix+fixed,False) != 'unseen'):
            raise ValueError(path)
        print(path,n,len(rows),'controls OK')
    print(len(before),'source files')
    return before


if __name__ == '__main__':
    check()
