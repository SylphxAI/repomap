"""Construct signature migration tasks and the independent static oracle."""
import ast
import collections
import hashlib
import inspect
import json
from pathlib import Path
import re
import tarfile

ART = Path('../.local').resolve()
ARCHIVE = '8d3ed8ec5c88c1c95f5e558612a725450d2452813ddad5e58fdb1a53b1209b78'


def digest(x):
    return hashlib.sha256(x).hexdigest()


def encode(x):
    return json.dumps(x, sort_keys=True, separators=(',', ':')).encode()


def snapshot():
    src = ART/'3.11.14.xz'
    if digest(src.read_bytes()) != ARCHIVE:
        raise ValueError('archive')
    with tarfile.open(src) as f:
        for m in f:
            if not m.isfile() or not re.fullmatch(r'Python-3\.11\.14/Lib/(?:[A-Za-z_]\w*/)*[A-Za-z_]\w*\.py', m.name, flags=re.ASCII):
                continue
            try:
                s = f.extractfile(m).read().decode('utf-8')
                if s.startswith('\ufeff'): continue
                tree = ast.parse(s)
                compile(tree, '', 'exec')  # reject intentionally invalid fixtures; never eval/exec
            except (UnicodeError, SyntaxError, ValueError):
                continue
            yield m.name.split('/Lib/')[1], s, tree


def signature(d, keep):
    a = d.args
    P = inspect.Parameter
    positional = a.posonlyargs + a.args
    defaults = [P.empty]*(len(positional)-len(a.defaults)) + [None]*len(a.defaults)
    params = [P(arg.arg, P.POSITIONAL_ONLY if i < len(a.posonlyargs) else
                P.POSITIONAL_OR_KEYWORD if i < keep else P.KEYWORD_ONLY, default=defaults[i])
              for i,arg in enumerate(positional)]
    if a.kwarg:
        params.append(P(a.kwarg.arg, P.VAR_KEYWORD))
    return inspect.Signature(params)


def bind(sig, c):
    try:
        return sig.bind(*range(len(c.args)), **{k.arg:'kw:'+k.arg for k in c.keywords}).arguments
    except TypeError:
        return None


def library():
    sources, defs = {}, []
    calls = collections.defaultdict(list)
    for p,s,t in sorted(snapshot()):
        sources[p] = s
        if not re.search('(^|/)test',p):
            defs.extend((p,d) for d in t.body if isinstance(d, ast.FunctionDef) and not d.decorator_list
                        and d.args.args and not (d.args.vararg or d.args.kwonlyargs))
        imports = collections.defaultdict(set)
        for imp in t.body:
            if isinstance(imp,ast.ImportFrom) and not imp.level:
                for a in imp.names:
                    if not a.asname:
                        imports[a.name].add(f'{imp.module}.{a.name}')
            if isinstance(imp,ast.Import):
                for a in imp.names:
                    if not a.asname:
                        imports[a.name].add(a.name)
        for n in ast.walk(t):
            if (not isinstance(n,ast.Call) or not n.args or any(isinstance(v,ast.Starred) for v in n.args)
                or any(not v.arg for v in n.keywords)):
                continue
            f = n.func
            name = getattr(f,'id',getattr(f,'attr',None))
            if not name: continue
            ref = ast.unparse(f)
            if not re.fullmatch(r'\w+(?:\.\w+)*',ref):
                targets = ()
            elif '.' in ref:
                m = ref.rsplit('.',1)[0]
                targets = (ref,) if m in imports else ()
            else:
                targets = tuple(imports.get(ref,()))
            calls[name].append((p,n,targets))
    return sources,defs,calls


def frame(defs,calls):
    for p,d in defs:
        m = p[:-3].removesuffix('/__init__').replace('/','.')
        name = d.name
        pos = d.args.posonlyargs+d.args.args
        before = signature(d,len(pos))
        for keep in range(len(d.args.posonlyargs),len(pos)):
            after = signature(d,keep)
            sites = [(f,c,refs) for f,c,refs in calls[name] if f!=p and len(c.args)>keep]
            gold = [(f,c) for f,c,refs in sites if refs==(m+'.'+name,) and bind(before,c) is not None and bind(after,c) is None]
            if gold:
                yield dict(file=p,name=name,keep=keep,sites=sites,gold=gold,definition=d)


def site(f,c):
    return [f,c.lineno,c.col_offset,len(c.args)]


def insert(s,line,col):
    lines=s.splitlines(keepends=True)
    b=lines[line-1].encode()
    lines[line-1]=(b[:col]+b'*, '+b[col:]).decode()
    return ''.join(lines)


def fields(t):
    return [t[k] for k in ('file','name','keep')]


def describe(t):
    d=t['definition']
    names=[a.arg for a in d.args.posonlyargs+d.args.args]
    return dict(zip(('file','name','keep'),fields(t)),names=names,
                sites=[site(f,c) for f,c,_ in t['sites']],
                gold=[site(f,c) for f,c in t['gold']])


def sample(files,defs,calls):
    counts=collections.Counter((p,d.name) for p,d in defs)
    def key(t):return digest(encode([3840]+fields(t)))
    rows=sorted(frame(defs,calls),key=key)
    panel=[]
    used=set()
    for stratum,limit in [('multi',30),('single',40),('simple',20)]:
        n=0
        for t in rows:
            p,name,keep=fields(t)
            if (p,name) in used or counts[p,name]!=1:continue
            g=len(t['gold']); m=len(t['sites'])
            if g>8 or m>20:continue
            if stratum=='simple':
                if m!=g:continue
            else:
                if m<2*g or (len(set(f for f,c in t['gold']))>1)!=(stratum=='multi'):continue
            d=t['definition']; pos=d.args.posonlyargs+d.args.args
            if not all(re.fullmatch('[a-zA-Z_]\\w*',a.arg,flags=re.ASCII) for a in pos):continue
            a=pos[keep]
            new=insert(files[p],a.lineno,a.col_offset)
            try:compile(new,'','exec')
            except SyntaxError:continue
            panel.append(dict(t,stratum=stratum,edited=new))
            used.add((p,name)); n+=1
            if n==limit:break
    return sorted(panel,key=key)

if __name__=='__main__':
    files,defs,calls=library()
    panel=sample(files,defs,calls)
    print(len(files),len(panel),digest(encode(list(map(describe,panel)))))
    for k in ('multi','single','simple'):
        sub=[t for t in panel if t['stratum']==k]
        print(k,len(sub),len(set(t['file'] for t in sub)),sum(len(t['gold']) for t in sub),sum(len(t['sites']) for t in sub))
