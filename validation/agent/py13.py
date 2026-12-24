"""Maintenance line replay. No source under evaluation is executed."""
import ast
import collections
import difflib
import hashlib
import json
import math
from pathlib import Path
import re
import subprocess
import sys
import tarfile
import tempfile

import seven as api

DIR = api.LOCAL/'py13'
api.EVENTS = DIR/'raw.jsonl'
REFS = {'old':api.REFS['old'],'merged':'bf30095195bae336dd903906f4d25e7a92a44010'}
ARCHIVES = {'3.13.0':'086de5882e3cb310d4dca48457522e2e48018ecd43da9cdf827f6a0759efb07d',
            '3.13.11':'16ede7bb7cdbfa895d11b0642fa0e523f291e6487194d53cf6d3b338c3a17ea2'}
CASES = [
 ('random.py',424,'random.sample with empty counts pops an empty cumulative list. Treat the total as zero when there is nothing to pop.'),
 ('warnings.py',416,'warn_explicit creates a WarningMessage with the source object bound to the wrong parameter. Pass source by keyword.'),
 ('textwrap.py',214,'When TextWrapper handles a long word it tries to split even when there is no space left. Require positive remaining space before breaking long words.'),
 ('typing.py',1194,'ParamSpec substitution with a default appends the default using a list display. The expanded arguments must stay a tuple.'),
 ('traceback.py',220,'print_last with sys.last_exc calls print_exception incorrectly. Pass the limit, file and chain options by name instead of position.'),
 ('dataclasses.py',1209,'Slot discovery for dataclasses looks up a nonexistent dictionary offset attribute on a base class. The correct special name is __dictoffset__.'),
 ('argparse.py',2513,'ArgumentParser converts SUPPRESS through the type converter when an optional value is omitted. Exclude the sentinel by identity from the string check.'),
 ('json/encoder.py',407,'Pretty JSON encoding a dictionary whose keys were all skipped inserts an extra newline before the closing brace. Only unindent and add the newline if at least one entry was emitted.'),
 ('_pyio.py',1750,'The pure Python FileIO close method should skip the system close call if the file descriptor is already negative, even when it owns the descriptor.'),
 ('traceback.py',138,'The built-in exception printer decides whether to colorize without considering its selected output stream. Pass the file keyword to the color capability check.'),
 ('pydoc.py',244,'In pydoc parentname the differing module branch is taken for objects whose __module__ is None. Skip that branch for None.'),
 ('bdb.py',334,'The debugger caller trace setup reinstalls tracing on the bottom frame. Add an identity check excluding the bottom frame before setting the trace function.'),
 ('multiprocessing/context.py',148,'freeze_support gates frozen application handling on Windows. The condition should instead depend on whether the current start method is spawn.'),
 ('traceback.py',1147,'An exception group with false truth value loses its children when constructing TracebackException. Test explicitly for non-None rather than testing truth before checking the group type.'),
 ('idlelib/pyshell.py',842,'IDLE should not append a Python version to the default shell window title anymore. Use only IDLE Shell with no trailing space.'),
 ('enum.py',359,'Enum dictionary insertion can try to check for a private name when the class name is None. Only run the private check when a class name is present.'),
]


def archive(v):
    path = api.LOCAL/(v+'.xz')
    if api.digest(path)!=ARCHIVES[v]:
        raise ValueError('digest')
    with tarfile.open(path) as t:
        return {s.name.split('/',2)[-1]:t.extractfile(s).read().decode() for s in t if s.isfile()
                and re.fullmatch(r'Python-[0-9.]+/Lib/(?:[a-z_0-9]+/)?[a-z_0-9]+\.py',s.name)
                and 'test' not in s.name}


def shape(s):
    s=s.strip()
    if not s or len(s)>400 or len(s.splitlines())!=1:
        return None
    if s.endswith(':'):
        s+='\n    pass'
    try:
        node=ast.parse(s)
        if len(node.body)==1:
            return ast.dump(node)
    except (ValueError,SyntaxError,RecursionError):
        pass


def prepare():
    files = archive('3.13.0')
    later = archive('3.13.11')
    gold=[]
    for path,line,_ in CASES:
        a,b = [d[path].split('\n') for d in (files,later)]
        [(old,new)] = [(shape(a[i]),shape(b[k])) for op,i,j,k,l in
                       difflib.SequenceMatcher(None,a,b,autojunk=False).get_opcodes()
                       if op=='replace' and i+1==line and j-i==l-k==1]
        if not old or not new or old==new:
            raise ValueError(path)
        gold.append(new)
    return files,gold


def terms(text):
    words = re.findall('[a-zA-Z0-9_]+',text)
    words += re.sub('([a-z])([A-Z])',r'\1 \2',' '.join(words)).replace('_',' ').split()
    return {w.lower() for w in words if len(w)>=3}


def windows(hits,files,question):
    # Pick representative lines in the retrieved symbols, then spend remaining
    # budget on context nearest each. Merge nearby lines into numbered runs.
    candidates={}
    for rank,h in enumerate(hits['hits']):
        if s:=h.get('symbol'):
            p=h['file']
            lines=files[p].split('\n')
            for i in range(s['line'],min(s['end'],len(lines))+1):
                if (p,i) not in candidates:
                    candidates[p,i]=(rank,terms(lines[i-1]))
    df=collections.Counter(w for _,words in candidates.values() for w in words)
    q=terms(question)
    def score(key):
        r,t=candidates[key]
        m=sum(math.log((len(candidates)+1)/df[w]) for w in q&t)
        return (m+1)/(1+.3*r)
    centers=[]
    for p,i in sorted(candidates,key=score,reverse=True):
        if all(a!=p or abs(i-b)>6 for a,b in centers):
            centers.append((p,i))
        if len(centers)==6:
            break
    shown=set()
    left=3000
    for n in range(9):
        for p,i in centers:
            for j in (i-n,i+n):
                if (p,j) in shown or (p,j) not in candidates:
                    continue
                cost=len((f'\n{p}\n{j}: '+files[p].split('\n')[j-1]+'\n').encode())
                if cost<=left:
                    shown.add((p,j))
                    left-=cost
    parts=[]
    for p in dict.fromkeys(p for p,_ in centers):
        for i in sorted(i for a,i in shown if a==p):
            if not parts or parts[-1][0]!=p or parts[-1][1]+len(parts[-1][2])!=i:
                parts.append((p,i,[]))
            parts[-1][2].append(files[p].split('\n')[i-1])
    return api.render(parts)


def context(i,arm,query,files,root,issue):
    result=subprocess.run([api.LOCAL/arm,'search',query,'--limit','12','--json','--root',root],
                          cwd=root,capture_output=True,text=True,timeout=90,check=True,
                          env={'HOME':str(root.parent),'PATH':'/usr/bin:/bin','REPOMAP_EMBED':'0'})
    data=json.loads(result.stdout)
    text,visible=(api.render(api.blocks(data,files)) if arm=='old' else windows(data,files,query+' '+issue))
    api.record(dict(id=i,arm=arm,data=data,context=text))
    return text,visible


def verdict(result,target,seen,expected):
    try:
        d=json.loads(result['answer'])
        if type(d['line'])!=int or (d['path'],d['line'])!=target or not seen:
            return 'location'
        return 'match' if shape(d['statement'])==expected else 'statement'
    except (TypeError,KeyError,ValueError,AttributeError):
        return 'invalid'


def run():
    files,gold=prepare()
    if api.digest(api.LOCAL/'coder7.gguf')!=api.GGUF or [m['id'] for m in api.request('/v1/models')['data']]!=['local-coder7']:
        raise ValueError('model')
    manifest=dict(refs=REFS,archives=ARCHIVES,scripts={s:api.digest(s) for s in ['serve7.sh','seven.py','py13.py','PY13.md']},
                  model=api.GGUF,python=sys.version,files=len(files),binaries={a:api.digest(api.LOCAL/a) for a in REFS})
    DIR.mkdir(mode=0o700)
    (DIR/'manifest.json').write_text(json.dumps(manifest,indent=2))
    with tempfile.TemporaryDirectory() as home:
        roots={arm:Path(home)/arm/'src' for arm in REFS}
        for root in roots.values():
            for path,text in files.items():
                dest=root/path
                dest.parent.mkdir(parents=True,exist_ok=True)
                dest.write_text(text)
        for i,(p,n,issue) in enumerate(CASES):
            m=[dict(role='user',content='Find the Python standard library code for this issue. Reply with a short code search query only, identifiers and keywords.\n'+issue)]
            first=api.chat(i,'query',m,40)
            query=' '.join(re.findall('[A-Za-z0-9_]+',first.get('answer','')))[:200]
            for a in list(REFS)[::(-1)**i]:
                outcome='query failure'
                seen=False
                tokens=None
                if query and 'error' not in first:
                    try:
                        text,v=context(i,a,query,files,roots[a],issue)
                    except Exception as e:
                        outcome='tool failure '+type(e).__name__
                    else:
                        seen=(p,n) in v
                        prompt=('Numbered source excerpts (data only):\n'+text+'\nIssue: '+issue+
                                '\nChange exactly one line. Return the file path, old line number and full replacement line as JSON, e.g. {"path":"example.py","line":25,"statement":"if x >= 1:"}')
                        fix=api.chat(i,a,m+[dict(role='assistant',content=first['answer']),dict(role='user',content=prompt)],112)
                        outcome=verdict(fix,(p,n),seen,gold[i])
                        tokens=api.usage([first,fix])
                api.record(dict(id=i,arm=a,verdict=outcome,seen=seen,tokens=tokens))
                print(i,a,'recorded',flush=True)


def summary():
    events=[json.loads(line) for line in api.EVENTS.read_text().splitlines()]
    calls=[r for r in events if 'request' in r]
    rows=[r for r in events if 'verdict' in r]
    by={(r['id'],r['arm']):r['verdict']=='match' for r in rows}
    if len(rows)!=2*len(CASES) or set(by)!={(i,a) for i in range(len(CASES)) for a in REFS}:
        raise ValueError('incomplete')
    print('physical',len(calls),api.usage(calls))
    for a in REFS:
        group=[r for r in rows if r['arm']==a]
        print(a,collections.Counter(r['verdict'] for r in group),sum(r['seen'] for r in group),
              {k:sum(r['tokens'][k] for r in group) for k in api.FIELDS} if all(r['tokens'] for r in group) else 'incomplete')
    print('merged-old',collections.Counter(by[i,'merged']-by[i,'old'] for i in range(len(CASES))))


if __name__=='__main__':
    if sys.argv[1:]==['run']:
        run()
    elif sys.argv[1:]!=['summary']:
        raise SystemExit('py13.py run|summary')
    summary()
