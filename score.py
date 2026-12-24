"""Deterministic offline reduction only. No imports from analysed files or calls to contestants."""
import json, ast, re, os, sys, itertools, collections, csv, random, math, statistics, subprocess
from pathlib import Path
D=Path(__file__).resolve().parent
os.chdir(D)
T='baseline candidate ty pyright mypy pyrefly basedpyright zuban'.split(); S=['cold','warm']
L={x['id']:x for x in map(json.loads,open('labels'))}
X={x['id']:x for x in map(json.loads,open('inputs'))}
assert list(L)==list(X) and len(X)==408
seen=collections.Counter(); examples={}
rules={'missing-argument','positional-only-parameter-as-kwarg','too-many-positional-arguments','parameter-already-assigned','unknown-argument','unexpected-keyword','bad-argument-count','unexpected-positional-argument','bad-keyword-argument','call-arg','reportCallIssue','binding','arity'}
def locs(edit,phase):
 return sorted((f,n.lineno,n.col_offset+1,n.end_col_offset+1) for f,text in X[edit][phase].items() for n in ast.walk(ast.parse(text)) if isinstance(n,ast.Call))
def calls(t,r,edit,phase):
 out=r['out'];explicit=False;cov=True;checked=None;g=[];sites=L[edit]['sites']; issues=[]
 def add(rule,path,l,col):
  key=t+':'+str(rule); seen[key]+=1; examples.setdefault(key,edit+' '+phase)
  if rule in rules:g.append((Path(path).name,l,col))
  else:issues.append(str(rule))
 if t in T[:2]:
  doc=json.loads(out);v=doc['verification'];checked=v['checked_calls'];explicit=bool(v['skipped'] or v.get('incomplete') or doc.get('deferred_files') or doc.get('deferred_dirs'));cov=checked>=sum(s[-1]!='decoy' for s in sites)
  for d in v['diagnostics']:add(d['kind'],d['file'],d['line'],d.get('column'))
 elif t in ('pyright','basedpyright'):
  obj=json.loads(out); assert obj['summary']['filesAnalyzed']>=len(X[edit][phase])
  for d in obj['generalDiagnostics']:
   p=d['range']['start'];add(d.get('rule'),d['file'],p['line']+1,p['character']+1)
 elif t=='ty':
  for run in json.loads(out)['runs']:
   for d in run['results']:
    p=d['locations'][0]['physicalLocation'];add(d['ruleId'],p['artifactLocation']['uri'],p['region']['startLine'],p['region']['startColumn'])
 elif t=='pyrefly':
  for d in json.loads(out)['errors']:add(d['name'],d['path'],d['line'],d['column'])
 elif t=='mypy':
  for line in out.splitlines():
   if not line.strip():continue
   d=json.loads(line);code=d['code']
   if code=='misc' and 'gets multiple values for keyword argument' in d['message']:
    seen['mypy:misc-multiple']+=1;examples.setdefault('mypy:misc-multiple',edit+' '+phase);code='call-arg'
   add(code,d['file'],d['line'],d['column']+1)
 elif t=='zuban':
  for line in out.splitlines():
   if ': error:' not in line:continue
   m=re.fullmatch(r'(.+?\.py):(\d+):(\d+): error: .*\[([a-z-]+)\]\s*',line); assert m,line
   add(m[4],m[1],int(m[2]),int(m[3]))
  assert 'source file' in out,out[:400]
 else:raise ValueError(t)
 if issues:raise ValueError(('unclassified',issues))
 spans=locs(edit,phase)
 if sites and phase=='after':assert [list(z) for z in spans]==[s[:4] for s in sites]
 alarms=set()
 for f,l,c in g:
  hits=[str(i) for i,(p,b,x,y) in enumerate(spans) if p==f and b==l and (c is None or x<=c<y)]
  alarms.add(hits[0] if len(hits)==1 else f'!{f}:{l}:{c}')
 return alarms,explicit,cov,checked
def reduce_row(z):
 i=z['id'];t=z['tool'];rs=z['runs'];a=L[i];sites=a['sites'];phase=z['state'];b=i.endswith('B');dyn=i.startswith('D');target={str(j) for j,s in enumerate(sites) if s[4] and not s[5]};assert b==bool(target)
 prior={str(j) for j,s in enumerate(sites) if not s[4]}; before=set();after=set();explicit=False;cov=True;checked=None;fail='';cost=sum(r['ns'] for r in rs.values());aftercost=rs.get('after',{}).get('ns');rss=max(r['rss'] for r in rs.values())
 if any(r['timeout'] for r in rs.values()) or cost>20_000_000_000:fail='timeout'
 elif any(r['code'] not in (0,1) for r in rs.values()):fail='exit'
 else:
  if t not in T[:2]:before=calls(t,rs['before'],i,'before')[0]
  after,explicit,cov,checked=calls(t,rs['after'],i,'after')
 pred=after-before-prior;clear=not (fail or explicit or pred);covered=not (fail or explicit or not cov)
 return dict(id=i,tool=t,state=phase,repo=a['repo'],expected=sorted(target),before=sorted(before),after=sorted(after),pred=sorted(pred),checked=checked,explicit=explicit,under=not cov,fail=fail,clear=clear,exact=bool(covered and not dyn and pred==target),tp=len(pred&target),fp=len(pred-target),fn=len(target-pred),ns=cost,after_ns=aftercost,rss=rss)
def read():
 subprocess.run(['sha256sum','-c','--quiet','LOCK','SEAL','RAW'],check=True)
 rows={}
 for i in L:
  for z in map(json.loads,open('raw/'+i)):
   key=(i,z['tool'],z['state']);assert z['id']==i and key not in rows
   rows[key]=reduce_row(z)
 assert set(rows)==set(itertools.product(L,T,S))
 return rows

def pct(x,y):return round(100*x/y,6) if y else None
def p99(values):return sorted(values)[math.ceil(.99*len(values))-1]
def summary(rows):
 b=[z for z in rows if z['id'].endswith('B')];r=[z for z in rows if z['id'].endswith('R')];repos=sorted({z['repo'] for z in b}); tp,fp,fn=[sum(z[k] for z in rows) for k in ('tp','fp','fn')];per=[]
 for repo in repos:
  zz=[z['exact'] for z in b if z['repo']==repo];per.append(sum(zz)/len(zz))
 d=dict(edits=len(rows),projects=len(per),breaks=len(b),exact=sum(z['exact'] for z in b),macro=round(statistics.mean(per)*100,6) if per else None,controls=len(r),correct=sum(z['exact'] for z in r),control_pct=pct(sum(z['exact'] for z in r),len(r)),tp=tp,fp=fp,fn=fn,precision=pct(tp,tp+fp),recall=pct(tp,tp+fn),false_clear=sum(z['clear'] for z in b),fail=sum(bool(z['fail']) for z in rows),explicit=sum(z['explicit'] for z in rows),under=sum(z['under'] for z in rows),challenge_clear=sum(z['clear'] for z in rows if z['id'].startswith('D')),p50_ms=statistics.median(z['ns'] for z in rows)/1e6,p99_ms=p99([z['ns'] for z in rows])/1e6,after_p99_ms=p99([z['after_ns'] or z['ns'] for z in rows])/1e6,rss_max_kib=max(z['rss'] for z in rows),rss_p99_kib=p99([z['rss'] for z in rows]))
 return d

def groups(rows):
 for p,t,state in itertools.product('HCD',T,S):
  ids=[i for i in L if i.startswith(p)];g={'panel':ids}
  if p!='D':
   for i in ids:
    for tag in ['project:'+L[i]['repo']]+['group:'+k for k in L[i]['groups']]:g.setdefault(tag,[]).append(i)
  for k,sub in g.items():yield dict(panel=p,tool=t,state=state,group=k,**summary([rows[i,t,state] for i in sub]))

def csvout(path,items):
 a=list(items)
 with open(path,'w') as f:
  w=csv.DictWriter(f,fieldnames=list(a[0]),lineterminator='\n');w.writeheader();w.writerows(a)
if __name__=='__main__':
 rows=read()
 with open('scores','w') as f:
  for z in rows.values():print(json.dumps(z,separators=(',',':')),file=f)
 csvout('summary.csv',groups(rows))
 for k in sorted(seen):print(k,seen[k],examples[k])
