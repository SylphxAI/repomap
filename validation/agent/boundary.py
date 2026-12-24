"""Boundary-repair development trial. Only pinned Debian Python library sources."""
import ast
import collections
import hashlib
import inspect
import json
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import types

import seven as api

ROOT=api.LOCAL/'boundary'
api.EVENTS=ROOT/'raw.jsonl'
REF='bf30095195bae336dd903906f4d25e7a92a44010'
ARMS=('definition','graph','lexical')
OPS={'<':'<=','<=':'<','>':'>=','>=':'>'}
CMP=r'(?<![<>\-])(?:<=?|>=?)(?![<>])'


def sources():
    out={}
    for row in Path('boundary.sha256').read_text().splitlines():
        digest,file=row.split()
        buf=(Path('/usr/lib/python3.11')/file).read_bytes()
        if hashlib.sha256(buf).hexdigest()!=digest:
            raise ValueError('stdlib version')
        out[file]=buf.decode()
    return out


def tasks():
    # File, single mutation line, API, pure reproducer and independent inputs.
    for line,name in ((431,'mean'),(520,'harmonic_mean'),(525,'harmonic_mean'),(354,'harmonic_mean'),
                      (861,'variance'),(902,'pvariance'),(917,'stdev'),(935,'pstdev'),(946,'NormalDist.from_samples')):
        yield 'statistics',line,name,lambda m,x,n=name: (m.NormalDist.from_samples if '.' in n else getattr(m,n))(x),[[],[1],[0],[0,2],[2,4],[2,4,6],[-1,3]]
    for line,name in ((983,'covariance'),(1011,'correlation'),(1068,'linear_regression')):
        yield 'statistics',line,name,lambda m,x,n=name:getattr(m,n)(x,x[::-1]),[[],[1],[1,2],[2,4,6],[1,1]]
    for line in (789,793):
        yield 'statistics',line,'quantiles',lambda m,x:m.quantiles(x[0],n=x[1]),[([1,2,3],1),([1,2],4),([1],2),([2,4,5],3),([1,2,3],0)]
    yield 'statistics',1224,'NormalDist.inv_cdf',lambda m,s:m.NormalDist(0,s).inv_cdf(.5),[0,1,2,-1]
    for line in (695,704,705,706):
        yield 'difflib',line,'get_close_matches',lambda m,x:m.get_close_matches('a',['a','ab','ba'],n=x[0],cutoff=x[1]),[(0,.6),(1,1),(3,.5),(2,0),(2,.6)]
    yield 'difflib',1175,'context_diff',lambda m,x:list(m.context_diff(x,['a'])),[['b'],[],['a'],['a','b']]
    yield 'difflib',647,'SequenceMatcher.quick_ratio',lambda m,x:m.SequenceMatcher(None,*x).quick_ratio(),[('aa','a'),('a','b'),('ab','ab'),('','')]
    yield 'string',200,'Formatter.vformat',lambda m,x:m.Formatter().vformat(x,(1,2),{}),['{0:{1}}','{0}','abc','{3}']
    for line in (255,259):
        yield 'textwrap',line,'TextWrapper.wrap',lambda m,x:m.TextWrapper(width=x[0],max_lines=x[1],subsequent_indent='   ').wrap('a long word'),[(5,1),(6,1),(4,1),(10,2),(15,3)]
    for line in (569,608):
        yield 'pprint',line,'PrettyPrinter.format',lambda m,x:m.PrettyPrinter().format(x,{},1,0),[[[2,3]],{'a':{'b':2}},[],1,[2]]
    for line in (416,):
        yield 'ipaddress',line,'IPv4Address',lambda m,x:m.IPv4Address(x),[0,1,2**32-1,'192.0.2.3','1.2.3.255',-1,'1.2.3.256']
    for line in (1721,1808,1816):
        yield 'ipaddress',line,'IPv6Address',lambda m,x:str(m.IPv6Address(x)),['::1','1:2:3:4:5:6::8','2001:db8::1','1:0:0:2:0:0:3:4','1:0:2:3:4:5:6:7','abc']
    yield 'ipaddress',232,'summarize_address_range',lambda m,x:list(m.summarize_address_range(m.IPv4Address(1),m.IPv4Address(x))),[0,1,2,3,7]
    for line in (960,966,970):
        yield 'ipaddress',line,'subnets',lambda m,x:list(m.IPv4Network('192.0.2.0/30').subnets(new_prefix=x)),[29,30,31,32,33]
    for line in (1007,1014):
        yield 'ipaddress',line,'supernet',lambda m,x:m.IPv4Network('192.0.2.0/30').supernet(new_prefix=x),[0,2,29,30,31]
    for line in (1041,1042):
        yield 'ipaddress',line,'subnet_of',lambda m,x:m.IPv4Network(x).subnet_of(m.IPv4Network('192.0.2.0/30')),['192.0.2.0/31','192.0.2.2/31','192.0.2.0/30','192.0.2.4/32']
    for line in (67,73):
        yield 'reprlib',line,'Repr.repr_list',lambda m,x:m.Repr().repr_list(list(range(x[0])),x[1]),[(1,0),(6,1),(7,1),(0,0),(4,3)]
    for line in (112,121):
        yield 'reprlib',line,'Repr.repr_dict',lambda m,x:m.Repr().repr_dict(dict.fromkeys(range(x[0])),x[1]),[(1,0),(4,1),(7,1),(0,0),(4,3)]
    yield 'reprlib',128,'Repr.repr_str',lambda m,x:m.Repr().repr_str('x'*x,3),[28,27,30,35,0]
    yield 'reprlib',137,'Repr.repr_int',lambda m,x:m.Repr().repr_int(10**x,3),[39,40,41,20,0]
    yield 'graphlib',146,'TopologicalSorter.is_active',active,[{}, {'a':[]},{'b':['a']}]


def active(m,x):
    t=m.TopologicalSorter(x)
    t.prepare()
    return t.is_active()


def probe(module,src,fn,xs):
    obj=types.ModuleType(module)
    exec(compile(src,module+'.py','exec'),obj.__dict__)
    results=[]
    for x in xs:
        try:
            results.append('returns '+repr(fn(obj,x)))
        except Exception as e:
            results.append('raises '+type(e).__name__)
    return results


def change(src,n):
    lines=src.split('\n')
    [m]=re.finditer(CMP,lines[n-1])
    lines[n-1]=lines[n-1][:m.start()]+OPS[m.group()]+lines[n-1][m.end():]
    return '\n'.join(lines),m.group()


def panel(files):
    for module,n,name,fn,xs in tasks():
        file=module+'.py'
        clean=files[file]
        src,op=change(clean,n)
        expected=probe(module,clean,fn,xs)
        broken=probe(module,src,fn,xs)
        restored,_=change(src,n)
        if expected==broken or restored!=clean or probe(module,restored,fn,xs)!=expected:
            raise ValueError((module,n,'control'))
        j=next(j for j,(a,b) in enumerate(zip(expected,broken)) if a!=b)
        expr='TopologicalSorter(x) after prepare(): is_active()'
        if fn!=active:
            lam,=[a for a in ast.walk(ast.parse(inspect.getsource(fn).strip())) if isinstance(a,ast.Lambda)]
            expr=ast.unparse(lam.body)
        if 'getattr' in expr:
            expr='m.'+name+'(x'+(',x[::-1]' if 'x[::-1]' in expr else '')+')'
        bug=f'{module}.py API {name}: with m the module and x={xs[j]!r}, {expr} {broken[j]} but should be: {expected[j]}.'
        yield file,n,name,src,op,bug


def context(root,file,name,src,arm):
    lines=src.split('\n')
    def run(*cmd):
        env={'PATH':'/usr/bin:/bin','HOME':str(root.parent),'REPOMAP_EMBED':'0'}
        return subprocess.check_output(cmd,cwd=root,env=env,stderr=subprocess.PIPE,timeout=60,text=True)
    short=name.split('.')[-1]
    parts=[]
    if arm=='graph':
        data=json.loads(run(api.LOCAL/'merged','context',file+':'+name,'--json'))
        for s in [data['symbol']]+[h['symbol'] for h in data['callees']]:
            if s['file']==file:
                parts.append((s['line'],s['end']))
    else:
        hits=run('rg','--no-config','-n','^ *(class|def) '+short+r'\b',file)
        for row in hits.splitlines():
            n=int(row.split(':')[0]); end=n
            indent=len(lines[n-1])-len(lines[n-1].lstrip())
            for line in lines[n:]:
                if line.strip() and len(line)-len(line.lstrip())<=indent:
                    break
                end+=1
            parts.append((n,end))
        if arm=='lexical':
            # Include out-of-function alternatives after the exact matches.
            parts.append((1,len(lines)))
    text=''
    table={}
    seen=set()
    for a,b in parts:
        for n in range(a,b+1):
            if n in seen:
                continue
            seen.add(n)
            line=lines[n-1].rstrip()
            if not line or line.lstrip().startswith('#'):
                continue
            match=list(re.finditer(CMP,line))
            if arm!='definition' and not match and not re.match(r'^ *(class|def) ',line):
                continue
            more=f'{n}|{line}\n'
            if len((text+more).encode())>4400:
                return text,table
            text+=more
            if len(match)==1:
                table[n]=match[0].group()
    return text,table


def predict(i,arm,bug,text):
    prompt=f'''Repair one off-by-one comparison in this Python library. Regression report: {bug}
Use the edit tool: pick the faulty line number before | and give its corrected comparison operator. Fix only strict vs inclusive, preserving direction. Return JSON with keys line (integer) and op (new operator). Do not change docs or comments. Excerpt, possibly noncontiguous:\n{text}'''
    schema={'type':'object','additionalProperties':False,'properties':{'line':{'type':'integer'},'op':{'enum':list(OPS)}},'required':['line','op']}
    body=dict(model='local-coder7',messages=[dict(role='user',content=prompt)],temperature=0,seed=3840+i,max_tokens=50,
              response_format=dict(type='json_object',schema=schema))
    call=dict(id=i,arm=arm,request=body)
    try:
        r=call['response']=api.request('/v1/chat/completions',body)
        call['usage']={k:r['usage'][k] for k in api.FIELDS}
        call['answer']=json.loads(r['choices'][0]['message']['content'])
    except Exception as e:
        call['error']=type(e).__name__
    return api.record(call)


def grade(src,table,answer,clean,task):
    if not isinstance(answer,dict) or type(answer.get('line'))!=int:
        return 'invalid'
    n=answer['line']
    if n not in table or OPS[table[n]]!=answer.get('op'):
        return 'invalid'
    result,_=change(src,n)
    if result!=clean:
        return 'different'
    # Never execute arbitrary model-selected changes. Require both exact
    # restoration and a fresh run of the full differential case battery.
    module,_,_,fn,xs=task
    return 'pass' if probe(module,result,fn,xs)==probe(module,clean,fn,xs) else 'tests'


def run():
    files=sources()
    suite=list(panel(files))
    if api.digest(api.LOCAL/'coder7.gguf')!=api.GGUF or api.request('/v1/models')['data'][0]['id']!='local-coder7':
        raise ValueError('server')
    ROOT.mkdir(mode=0o700)
    manifest=dict(ref=REF,binary=api.digest(api.LOCAL/'merged'),model=api.GGUF,python=sys.version,
        rg=subprocess.check_output(['rg','--version'],text=True),tasks=len(suite),
        scripts={p:api.digest(p) for p in ('BOUNDARY.md','boundary.sha256','boundary.py','seven.py','serve7.sh')})
    (ROOT/'manifest.json').write_text(json.dumps(manifest,indent=2))
    for i,((file,n,name,src,op,bug),task) in enumerate(zip(suite,tasks(),strict=True)):
        with tempfile.TemporaryDirectory() as d:
            root=Path(d)/'lib';root.mkdir()
            for p,f in files.items():
                (root/p).write_text(src if p==file else f)
            for arm in ARMS[i%3:]+ARMS[:i%3]:
                try:
                    text,table=context(root,file,name,src,arm)
                except Exception as e:
                    api.record(dict(id=i,arm=arm,retrieval=type(e).__name__))
                    text,table='',{}
                call=predict(i,arm,bug,text)
                verdict=grade(src,table,call.get('answer'),files[file],task)
                api.record(dict(id=i,arm=arm,verdict=verdict,visible=n in table,tokens=call.get('usage')))
                print(i,arm,'recorded',flush=True)


def summarize():
    events=[json.loads(s) for s in api.EVENTS.read_text().splitlines()]
    calls=[r for r in events if 'request' in r]
    rows=[r for r in events if 'verdict' in r]
    success={(r['id'],r['arm']):r['verdict']=='pass' for r in rows}
    count=len(list(tasks()))
    if len(rows)!=len(calls) or len(rows)!=3*count or set(success)!={(i,a) for i in range(count) for a in ARMS}:
        raise ValueError('incomplete')
    print('retrieval errors',sum('retrieval' in r for r in events))
    for a in ARMS:
        arm=[r for r in rows if r['arm']==a]
        print(a,collections.Counter(r['verdict'] for r in arm),sum(r['visible'] for r in arm),api.usage([r for r in calls if r['arm']==a]))
    for other in ('definition','lexical'):
        print('vs',other,collections.Counter(success[i,'graph']-success[i,other] for i in range(count)))


if __name__=='__main__':
    if sys.argv[1:]==['run']:
        run()
    elif sys.argv[1:]!=['summary']:
        raise SystemExit('run|summary')
    summarize()
