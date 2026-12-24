from extract import *
import random,copy
R=random.Random(4704)
H='zulip ansible sentry dagster pytorch ray nova airflow azure-cli cudf'.split()
C='kedro datasets poetry conan textual pdm click httpx botocore sanic'.split()
def get(p):
 ls=[json.loads(l) for l in open('found/'+p)]
 return [e for e in ls if not re.search(r'vendor|tutorial|fixtures|docs/|example',e['path']) and len(e['before'])<=14 and e['name'] not in ['_','object'] and e['before'][0][0] not in ['_','object']]
def repair(b):return [sum(k==0 for n,k,d in b),[n for n,k,d in b if k in (1,3)]]
def mutate(e,kind):
 a=e['old']; b=copy.deepcopy(a);kinds={k for _,k,_ in a}
 for i,(r,k,d) in enumerate(a):
  if kind=='slash' and k==1 and 4 not in kinds:
   for j in range(i+1):b[j][1]=0
  elif kind=='star' and k==1 and 2 not in kinds:
   for t in b[i:]:
    if t[1]==1:t[1]=3
  elif kind=='default' and k in (0,1,3) and d:b[i][2]=False
  elif kind=='rename' and k in (1,3) and 'updated_'+r not in [n for n,_,_ in a]:b[i][0]='updated_'+r
  else:continue
  try:sig(b)
  except ValueError:b=copy.deepcopy(a);continue
  if any(not good(b,c[-1]) for c in e['before']):return b
  b=copy.deepcopy(a) if kind!='slash' else b
 return None
def tags(a,b):
 x={n:(k,d) for n,k,d in a}; y={n:(k,d) for n,k,d in b}; same=x.keys()&y.keys();r=[]
 if x.keys()-same:r.append('rename-or-remove')
 if y.keys()-same:r.append('rename-or-add')
 if any(x[n][1]!=y[n][1] for n in same):r.append('default-change')
 if any(x[n][0]!=y[n][0] for n in same):r.append('kind-change')
 return r
inputs=open('hold/inputs','w'); labels=open('hold/labels','w');provenance=open('hold/origins','w')
def put(fp,**d):print(json.dumps(d,sort_keys=True,separators=(',',':')),file=fp)
def fun(name,a):return f'def {name}{sig(a)}:\n    pass\n\n'
def call(ref,c):return f'{ref}('+', '.join(['0']*c[0]+[k+'=0' for k in c[1]])+')'
def emit(e,idx,kind):
 h=kind=='history'; a=e['old'];b=e['new'];name=e['name']; s=e['before']; ref=s[0][0];imp=e['file']!=e['path']; path='client.py' if imp else 'api.py'; decoy=idx%3!=1; extra=idx%4 in [1,2]
 badsites=[j for j,c in enumerate(s) if not good(b,c[-1])];assert badsites
 fixed=[(e['after'][j][-1] if h else c[-1] if j not in badsites else repair(b)) for j,c in enumerate(s)]
 safe=next((v for v in [repair(a),repair(b),[0,[n for n,k,d in a if k in (1,3)]], [sum(k<2 for n,k,d in a),[]]] if good(a,v) and good(b,v)),None)
 rows=[(c[1],c[2],c[-1],fix,'real') for c,fix in zip(s,fixed)]
 if not h and safe and all(j in badsites for j in range(len(s))):rows.append((*s[0][1:3],safe,safe,'neighbour'))
 if extra:
  old=next((v for v in [[0,['unused_setting']], [0,[]],[19,[]]] if not good(a,v) and not good(b,v)),None)
  if old:rows.append(('prior_usage',False,old,old,'prior'))
 id=('H' if h else 'C')+str(idx).zfill(3);put(provenance,id=id,source=e)
 groups=[kind,'import' if imp else 'local',*tags(a,b)]
 if imp and ref!=name:groups.append('alias')
 if any(c[2] for c in s):groups.append('typed')
 if any(not c[2] for c in s):groups.append('untyped')
 if any(c[-1][1] for c in s):groups.append('keywords')
 if len(badsites)>1:groups.append('multi-break')
 if any(r[-1]=='prior' for r in rows):groups.append('prior')
 if any(good(b,c) and good(a,c) for _,_,c,_,_ in rows):groups.append('mixed')
 if decoy:groups.append('decoy')
 join=not h and idx%5==0 and len(rows)>1 and rows[0][:2]==rows[1][:2]
 if join:groups.append('shared-line')
 def render(now,fix):
  files={'api.py':fun(name,b if now else a)}
  if imp:files[path]='from api import '+name+(' as '+ref if ref!=name else '')+'\n\n'
  if decoy:files['other.py']=fun(name,[['value',1,False]])+f'def consume_value():\n    {name}(0)\n'
  spans=[];used={ref,name};prev=None
  for j,(fn,typed,c,repaired,why) in enumerate(rows):
   if (fn,typed)!=prev:
    prev=(fn,typed)
    while fn in used:fn+='_next'
    used.add(fn);files[path]+=f'\ndef {fn}()'+(' -> None' if typed else '')+':\n'
   if j==1 and join:files[path]=files[path][:-1]+'; '
   else:files[path]+='    '
   z=files[path];q=repaired if fix else c;txt=call(ref,q); line=z.count('\n')+1;col=len(z.split('\n')[-1])+1
   spans.append([path,line,col,col+len(txt),good(a,c),good(b,q),why]);files[path]+=txt+'\n'
  if decoy:spans.append(['other.py',5,5,8+len(name),True,True,'decoy'])
  for f,t in files.items():
   assert t.isascii();tree=A.parse(t)
   if f=='api.py':assert shape(tree.body[0])==(b if now else a)
   assert sorted((x.lineno,x.col_offset+1,x.end_col_offset+1) for x in A.walk(tree) if isinstance(x,A.Call))==sorted((l,c,d) for g,l,c,d,*_ in spans if g==f)
  return files,spans
 before,_=render(False,False)
 for fix in [False,True]:
  after,sites=render(True,fix);k=id+('R' if fix else 'B');assert bool([1 for *_,x,y,z in sites if x and not y])== (not fix)
  put(inputs,id=k,before=before,after=after);put(labels,id=k,repo=e['repo'],groups=groups,sites=sites)
for i,p in enumerate(H):
 es=get(p);assert len(es)>=10,(p,len(es));R.shuffle(es);es.sort(key=lambda e:-(int(len(e['before'])>1)+int(e['file']!=e['path'])+int(any(c[-1][1] for c in e['before']))))
 for j,e in enumerate(es[:10]):emit(e,10*i+j,'history')
for i,p in enumerate(C):
 es=get(p);R.shuffle(es);used=set();es.sort(key=lambda e:-(int(1<len(e['before'])<8)+int(e['file']!=e['path'])))
 for j,kind in enumerate('slash rename default star slash rename default star star star'.split()):
  for e in es:
   if e['name'] in used:continue
   b=mutate(e,kind)
   if b is not None:break
  else:
   kind=next(k for k in ['rename','default','star','slash'] if any(mutate(q,k) for q in es if q['name'] not in used));e=next(q for q in es if q['name'] not in used and mutate(q,kind));b=mutate(e,kind)
  used.add(e['name']);e['new']=b;emit(e,10*i+j,kind)
for i,(sig1,sig2,expression) in enumerate([('x','x, y','*args'),('x','y','**kw'),('x','*, x','*args'),('x','x, /','**kw'),('x=0','x','*args, **kw'),('x, y','x','*args'),('x, y=0','x, z=0','0, **kw'),('x, *, y','x, *, z','0, **kw')]):
 def dyn(params):return {'api.py':f'def convert({params}):\n    pass\n\ndef caller(args, kw):\n    convert({expression})\n'}
 put(inputs,id=f'D{i}',before=dyn(sig1),after=dyn(sig2));put(labels,id=f'D{i}',repo=None,groups=['dynamic'],sites=[])
