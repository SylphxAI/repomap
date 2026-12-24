"""Local named multi-file refactors; read CPython as data only."""
import ast
import collections
import json
from pathlib import Path
import re
import subprocess
import sys
import tempfile

import py13
import seven as api

ROOT=api.LOCAL/'migrate'
api.EVENTS=ROOT/'raw.jsonl'
TASKS='''wrap_future loop event_loop 3 1
_format_callback_source debug verbose 1 2
cmp shallow quick 1 1
b64decode validate strict 1 3
fdopen encoding charset 3 1
create_connection source_address bind_address 2 2
create_server backlog queue_size 2 1
formatdate usegmt gmt_style 3 3
parse_headers _class message_type 1 1
view_text contents body_text 1 1
import_module package base_package 2 1
families root master_widget 4 1
view_file _utest test_mode 1 1
askyesnocancel title caption 1 1
askokcancel message prompt_text 1 3
idle_formatwarning line source_line 6 1
_verbose_message verbosity min_level 1 2
run_module alter_sys update_sys 1 1
mkdtemp prefix name_prefix 3 1
get_path scheme layout 1 1'''.splitlines()
ARMS=('rg','graph','narrow')


def cases():
    modules={}
    for path,text in sorted(py13.archive('3.13.0').items()):
        try:
            modules[path]=(text,ast.parse(text))
        except SyntaxError:
            pass
    if len(modules)!=551:
        raise ValueError('staging')
    files={p:text.split('\n') for p,(text,_) in modules.items()}
    defs,calls=collections.defaultdict(list),collections.defaultdict(list)
    for p,(_,tree) in modules.items():
        for n in ast.walk(tree):
            if isinstance(n,ast.FunctionDef):
                defs[n.name].append((p,n))
            if isinstance(n,ast.Call):
                for kw in n.keywords:
                    calls[getattr(n.func,'id',getattr(n.func,'attr','')),kw.arg].append((p,kw))
    for task in TASKS:
        name,old,new,refs,sites=task.split()
        [(p,f)]=[(p,f) for p,f in defs[name] if any(a.arg==old for a in f.args.args+f.args.kwonlyargs)]
        [arg]=[a for a in f.args.args+f.args.kwonlyargs if a.arg==old]
        use=[n for n in ast.walk(f) if isinstance(n,ast.Name) and n.id==old]
        ext=calls[name,old]
        if (len(use),len(ext))!=(int(refs),int(sites)) or any(q==p for q,_ in ext):
            raise ValueError('counts')
        if any(isinstance(n,ast.Name) and n.id==new for n in ast.walk(f)):
            raise ValueError('collision')
        # Independent oracle changes AST fields; no patcher shared with agent.
        mutations=[(p,arg,'arg')]+[(p,n,'id') for n in use]+[(q,k,'arg') for q,k in ext]
        control=set()
        for q,node,attr in mutations:
            line=files[q][node.lineno-1]
            matches=list(re.finditer(r'\b'+old+r'\b',line))
            [j]=[j for j,m in enumerate(matches,1) if len(line[:m.start()].encode())==node.col_offset]
            control.add((q,node.lineno,j))
            setattr(node,attr,new)
        goal={q:ast.dump(modules[q][1]) for q,_,_ in mutations}
        for _,node,attr in mutations:
            setattr(node,attr,old)
        assert len(control)==len(mutations) and len(goal)>=2
        assert grade(files,goal,old,new,control)=='pass'
        assert grade(files,goal,old,new,set())!='pass'
        for q in goal:
            assert grade(files,goal,old,new,{c for c in control if c[0]!=q})!='pass'
        yield (name,old,new),files,goal,control


def grade(files,goal,old,new,selection):
    if {p for p,_,_ in selection}!=goal.keys():
        return 'files'
    for p in goal:
        lines=files[p].copy()
        for path,n,j in sorted(selection,reverse=True):
            if path==p:
                ms=list(re.finditer(r'\b'+old+r'\b',lines[n-1]))
                if not 1<=j<=len(ms):
                    return 'occurrence'
                m=ms[j-1]
                lines[n-1]=lines[n-1][:m.start()]+new+lines[n-1][m.end():]
        try:
            if ast.dump(ast.parse('\n'.join(lines)))!=goal[p]:
                return 'tree'
        except SyntaxError:
            return 'syntax'
    return 'pass'


def spans(root,files,arm,name):
    env={'HOME':str(root.parent),'PATH':'/usr/bin:/bin','REPOMAP_EMBED':'0'}
    def run(*cmd):
        return subprocess.check_output(cmd,cwd=root,env=env,stderr=subprocess.PIPE,timeout=60,text=True)
    if arm=='graph':
        data=json.loads(run(api.LOCAL/'merged','context',name,'--json'))
        s=data['symbol']
        yield s['file'],s['line'],s['end']
        for c in data['callers']:
            yield c['symbol']['file'],c['at'],c['at']+3
    else:
        # Expand each exact def by indentation, even if it is not first in rg.
        hits=run('rg','--no-config','--sort','path','-nwH','-g','*.py',name,'.')
        defs,rest=[],[]
        for row in hits.splitlines():
            p,n,line=row.split(':',2)
            p,n=p.removeprefix('./'),int(n)
            if re.match(r'^\s*def '+name+r'\b',line):
                end=n
                indent=len(line)-len(line.lstrip())
                for candidate in files[p][n:]:
                    if candidate.strip() and len(candidate)-len(candidate.lstrip())<=indent:
                        break
                    end+=1
                defs.append((p,n,end))
            else:
                rest.append((p,n,n+3))
        yield from defs+rest


def present(parts,files,focus=None):
    table={}
    text=''
    seen=set()
    for p,start,end in parts:
        header=f'\n{p}\n'
        for n in range(start,min(len(files[p]),end)+1):
            line=files[p][n-1].rstrip()
            if (p,n) in seen or not line or (focus and not re.search(r'\b'+focus+r'\b',line)):
                continue
            seen.add((p,n))
            idx=len(table)+1
            more=header+f'{idx}|{line}\n'
            if len((text+more).encode())>6200:
                return text,table
            text+=more
            header=''
            table[idx]=(p,n)
    return text,table


def propose(i,arm,task,ctx):
    name,old,new=task
    msg=f'''Rename parameter {old} of Python function {name} to {new}. Update the def, all uses inside that function, AND all caller keyword arguments. Leave all other identifiers, strings and comments alone.\nUse the rename tool. Give every ID before | requiring a change, followed by colon and which whole word occurrence of {old} on that line (1-based from left). Example: for 15|    return {name}({old}={old}) change only the keyword, output 15:1. If both occurrences change output 15:1 15:2. Include all files. Return ONLY space-separated ID:occurrence pairs.\n{ctx}'''
    payload=dict(model='local-coder7',messages=[dict(role='user',content=msg)],temperature=0,seed=3840+i,max_tokens=140)
    call=dict(id=i,arm=arm,request=payload)
    try:
        r=call['response']=api.request('/v1/chat/completions',payload)
        call['usage']={k:r['usage'][k] for k in api.FIELDS}
        call['answer']=r['choices'][0]['message']['content'].strip()
    except Exception as e:
        call['error']=type(e).__name__
    return api.record(call)


def parse(answer,table):
    tokens=answer.split()
    if not tokens or any(not re.fullmatch(r'[1-9]\d*:[1-9]\d*',s) for s in tokens):
        raise ValueError('invalid')
    return {(*table[int(s.split(':')[0])],int(s.split(':')[1])) for s in tokens}


def run():
    panel=list(cases())
    if api.digest(api.LOCAL/'coder7.gguf')!=api.GGUF or api.request('/v1/models')['data'][0]['id']!='local-coder7':
        raise ValueError('server')
    ROOT.mkdir(mode=0o700)
    manifest=dict(ref=py13.REFS['merged'],binary=api.digest(api.LOCAL/'merged'),model=api.GGUF,python=sys.version,
        rg=subprocess.check_output(['rg','--version'],text=True),source=py13.ARCHIVES['3.13.0'],
        scripts={p:api.digest(p) for p in ('MIGRATE.md','migrate.py','seven.py','py13.py','serve7.sh')})
    (ROOT/'manifest.json').write_text(json.dumps(manifest,indent=2))
    with tempfile.TemporaryDirectory() as d:
        root=Path(d)/'lib'
        for p,lines in panel[0][1].items():
            (root/p).parent.mkdir(parents=True,exist_ok=True)
            (root/p).write_text('\n'.join(lines))
        for i,(task,files,goal,control) in enumerate(panel):
            name,old,new=task
            for a in (ARMS[i%3:]+ARMS[:i%3]):
                try:
                    parts=list(spans(root,files,a,name))
                    text,table=present(parts,files,old if a!='rg' else None)
                except Exception as e:
                    api.record(dict(id=i,arm=a,retrieval=type(e).__name__))
                    text,table='',{}
                call=propose(i,a,task,text)
                try:
                    selection=parse(call['answer'],table)
                    verdict=grade(files,goal,old,new,selection)
                except (ValueError,KeyError):
                    verdict='invalid'
                visible=all((p,n) in table.values() for p,n,_ in control)
                api.record(dict(id=i,arm=a,verdict=verdict,visible=visible,tokens=call.get('usage')))
                print(i,a,'recorded',flush=True)


def summarize():
    events=[json.loads(s) for s in api.EVENTS.read_text().splitlines()]
    calls=[r for r in events if 'request' in r]
    rows=[r for r in events if 'verdict' in r]
    success={(r['id'],r['arm']):r['verdict']=='pass' for r in rows}
    if len(rows)!=len(calls) or len(rows)!=60 or set(success)!={(i,a) for i in range(20) for a in ARMS}:
        raise ValueError('incomplete')
    print('retrieval errors',sum('retrieval' in r for r in events))
    for a in ARMS:
        arm=[r for r in rows if r['arm']==a]
        print(a,collections.Counter(r['verdict'] for r in arm),sum(r['visible'] for r in arm),api.usage([r for r in calls if r['arm']==a]))
    for other in ('rg','narrow'):
        print('vs',other,collections.Counter(success[i,'graph']-success[i,other] for i in range(20)))


if __name__=='__main__':
    if sys.argv[1:]==['run']:
        run()
    elif sys.argv[1:]!=['summary']:
        raise SystemExit('run|summary')
    summarize()
