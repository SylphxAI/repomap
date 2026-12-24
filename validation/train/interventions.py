"""Open screening only. Interpret a very small behavioral fragment; never run target code."""
import ast
from collections import Counter, defaultdict
from math import log
import re
import warnings

from intent import words

_SKIP = set('the with when and self not that should would will which how this for any have get one python true false none return returns error raise exception expected actual result instead from into'.split())
_BAD = re.compile(r'\b(actual|currently|observed|returns?|raises?|got|fails?|receives?|produces?|gives?|output|wrong|prints?|error|unexpected|exception)\b',re.I)
_GOOD = re.compile(r'\b(should|expect(?:ed|ing)?|want(?:ed)?|correct|desired|must|instead|needs? to|supposed)\b',re.I)
_VALUE = re.compile(r'''(?<![\w.])(?:None|True|False|[+-]?[0-9]{1,9}|"[^"\n]{0,80}"|'[^'\n]{0,80}')(?![\w.])''')
_UNKNOWN = object()
_OK = ('normal',)


def value(v):
    if v is None or type(v) in (str,int,bool):
        return ('value',type(v).__name__,v)
    return _UNKNOWN


def cues(q):
    """Two-line context after each marker; expectation takes precedence for a whole line."""
    seen, goal = set(), set()
    target, ttl = None, 0
    for line in q[:20000].splitlines():
        errors = set(re.findall(r'\b[A-Z]\w{0,80}(?:Error|Exception|Warning)\b',line))
        expect = _GOOD.search(line)
        observe = _BAD.search(line)
        if expect or observe:
            target, ttl = (goal if expect else seen), 3
        elif ttl <= 0:
            target = None
        if errors:
            dest = target if target is not None else seen
            dest.update(('raise',e) for e in errors)
        if target is not None:
            for m in _VALUE.finditer(line):
                raw=m[0]
                if raw[0] in "'\"":
                    v=raw[1:-1]
                elif raw in ('True','False','None'):
                    v={'True':True,'False':False,'None':None}[raw]
                else:
                    v=int(raw)
                target.add(value(v))
        ttl-=1
    return seen-goal,goal-seen


def atom(node):
    if isinstance(node,ast.Constant):
        return value(node.value)
    if isinstance(node,ast.UnaryOp) and isinstance(node.op,ast.USub):
        inner=atom(node.operand)
        if inner is not _UNKNOWN and inner[1]=='int':
            return value(-inner[2])
    return _UNKNOWN


def effect(node):
    if isinstance(node,ast.Return):
        return atom(node.value) if node.value is not None else value(None)
    if isinstance(node,ast.Raise):
        exc = node.exc.func if isinstance(node.exc,ast.Call) else node.exc
        if isinstance(exc,(ast.Attribute,ast.Name)):
            return ('raise',exc.attr if isinstance(exc,ast.Attribute) else exc.id)
    return _UNKNOWN


def touched(node):
    return range(node.lineno,node.end_lineno+1)


def changes(tree, seen, goal):
    """Witnesses: bypass a named raise, replace an observed return, invert a branch."""
    for node in ast.walk(tree):
        old = effect(node)
        if old in seen:
            span = (node.lineno,node.end_lineno)
            if old[0]=='raise':
                yield span,node,'bypass',_OK
            else:
                for new in goal:
                    if new[0]=='value':
                        yield span,node,'replace',new
        if not isinstance(node,ast.If):
            continue
        # First statements only: a terminating branch and a concrete exit, or
        # suppress a reported raise when the branch is skipped. Unknown is not
        # evidence of the expected result, only of avoiding that statement.
        yes=effect(node.body[0])
        no=effect(node.orelse[0]) if node.orelse else _UNKNOWN
        for before,after in [(yes,no),(no,yes)]:
            if before in seen and (after in goal or (before[0]=='raise' and after is _UNKNOWN)):
                yield (node.test.lineno,node.test.end_lineno),node.test,'invert',after


def rank(files, q, paths):
    seen,goal=cues(q)
    productive=any(o[0]=='raise' for o in seen) or (seen and goal)
    if not productive:
        return False,[]
    terms=words(q[:20000])-_SKIP
    candidates={}
    df=Counter()
    for path in paths[:100]:
        data=files[path]
        if len(data)>524288:
            continue
        try:
            with warnings.catch_warnings():
                warnings.simplefilter('ignore')
                text=data.decode('utf-8-sig')
                tree=ast.parse(text)
        except (UnicodeError,SyntaxError,ValueError,RecursionError,OverflowError,SystemError):
            continue
        lines=text.split('\n')
        df.update(terms & words(text))
        scopes=defaultdict(set)
        for n in ast.walk(tree):
            if isinstance(n,(ast.ClassDef,ast.FunctionDef,ast.AsyncFunctionDef)):
                for i in touched(n):
                    scopes[i].add(n.name)
        for (a,b),_,kind,new in changes(tree,seen,goal):
            key=path,a,b
            if key not in candidates:
                near=terms & words(' '.join(lines[max(0,a-4):b+3]))
                local=terms & words(' '.join(scopes[a])+' '+path)
                candidates[key]=near,local,set()
            candidates[key][2].add((kind,new))
    ids={p:i for i,p in enumerate(paths)}
    def score(key):
        near,local,fixes=candidates[key]
        match=sum(1+log((len(ids)+2)/(df[t]+1)) for t in sorted(near|local))
        confirmed=any(new in goal for _,new in fixes)
        return (-(1+confirmed+.25*log(len(fixes)))*(1+match)/(1+ids[key[0]])**.35,ids[key[0]],key[1:])
    return True,sorted(candidates,key=score)
