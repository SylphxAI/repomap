"""Post-freeze sanity check of the locked labels. No imports from or execution of the inputs.
Cross-check Python binding by consuming argument slots directly (no inspect or extractor)."""
import ast,json,collections,itertools
from pathlib import Path
D=Path(__file__).resolve().parent

def load(name):
 return {x['id']:x for x in map(json.loads,open(D/name))}

def valid(sig,c):
 pos=sig.posonlyargs+sig.args
 given=len(c.args)
 if given>len(pos) and not sig.vararg:return False
 full={p.arg for p in pos[:given]}
 required={p.arg for p in pos[:len(pos)-len(sig.defaults)]}
 required.update(p.arg for p,v in zip(sig.kwonlyargs,sig.kw_defaults) if v is None)
 named={p.arg for p in sig.args+sig.kwonlyargs}
 for k in c.keywords:
  if k.arg not in named:
   if not sig.kwarg:return False
  elif k.arg in full:return False
  else:full.add(k.arg)
 return required<=full

def direct(tree):
 bindings={}
 for n in tree.body:
  if type(n)==ast.FunctionDef:
   assert not n.decorator_list
   name=n.name;value=n.args
  else:
   assert type(n)==ast.ImportFrom and n.module=='api' and not n.level
   [a]=n.names;value=a.name;name=a.asname or value
  assert name not in bindings;bindings[name]=value
 return bindings

def sites(files):
 result=[];defs={f:direct(ast.parse(s)) for f,s in files.items()}
 for f,s in files.items():
  for n in ast.parse(s).body:
   if type(n)!=ast.FunctionDef:continue
   for e in n.body:
    if type(e)==ast.Pass:continue
    assert type(e)==ast.Expr and type(e.value)==ast.Call and ast.dump(n.args)==ast.dump(ast.parse('def g(): pass').body[0].args)
    c=e.value;name=c.func.id;sig=defs[f][name];origin=f
    if type(sig)==str:
     origin='api.py';name=sig;sig=defs[origin][name]
    assert all(type(v)==ast.Constant for v in c.args+[k.value for k in c.keywords]);assert all(k.arg for k in c.keywords)
    assert len(set(k.arg for k in c.keywords))==len(c.keywords) and c.end_lineno==c.lineno
    result.append(([f,c.lineno,c.col_offset+1,c.end_col_offset+1],(origin,name),valid(sig,c),[len(c.args),[k.arg for k in c.keywords]]))
  assert sum(r[0][0]==f for r in result)==sum(type(c)==ast.Call for c in ast.walk(ast.parse(s)))
 return sorted(result)

labels=load('labels');x=load('inputs');o=load('origins')
assert set(labels)==set(x)=={k+suffix for k in o for suffix in 'BR'}|{'D'+str(k) for k in range(8)}
assert len(set(json.dumps([e['before'],e['after']]) for e in x.values()))==408
seen=set()
for p in 'HC':
 ids=[i for i in o if i[0]==p];repos=collections.Counter(o[i]['source']['repo'] for i in ids)
 assert len(ids)==100 and set(repos.values())=={10} and not seen.intersection(repos);seen.update(repos)
 counts=collections.Counter();classes=collections.Counter()
 for i in ids:
  src=o[i]['source'];assert x[i+'B']['before']==x[i+'R']['before']
  classes.update(labels[i+'B']['groups'])
  for end in 'BR':
   key=i+end;edit=x[key];lab=labels[key];assert lab['repo']==src['repo'] and lab['groups']==labels[i+'B']['groups']
   before=sites(edit['before']);after=sites(edit['after']);gold=lab['sites'];assert len(before)==len(after)==len(gold)
   broken=0;real=0
   for a,b,g in zip(before,after,gold):
    tag=g[-1];assert b[0]==g[:4] and a[1]==b[1]==('other.py' if tag=='decoy' else 'api.py',src['name'])
    assert [a[2],b[2]]==g[4:6] and a[0][:2]==b[0][:2]
    if tag=='real':
     assert a[3]==src['before'][real][-1]
     if end=='R' and p=='H':assert b[3]==src['after'][real][-1]
     real+=1
    else:assert a[3]==b[3]
    if end=='B':assert a[3]==b[3]
    if a[2] and not b[2]:assert tag=='real';broken+=1
    counts[(end,tag,a[2],b[2])]+=1
   assert real==len(src['before']) and bool(broken)==(end=='B')
 print(p,dict(sorted(repos.items())))
 print(dict(sorted(classes.items())))
 for k,n in sorted(counts.items()):print(*k,n)
print('All 400 static reviews cross-checked including target, location, validity, stale/repair and coverage; 8 dynamic held apart.')
