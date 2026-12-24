import sys,subprocess as sp, ast as A, json, inspect, re, functools, warnings
from collections import Counter
warnings.filterwarnings('ignore',category=SyntaxWarning)
P=inspect.Parameter
F=(A.FunctionDef,A.AsyncFunctionDef)
def shape(d):
 a=d.args; ar=[]
 for i,ls in enumerate([a.posonlyargs,a.args,[a.vararg],a.kwonlyargs,[a.kwarg]]):
  for j,x in enumerate(ls):
   if x:ar.append([x.arg,i,(len(ar)>=len(a.posonlyargs)+len(a.args)-len(a.defaults) if i<2 else i==3 and a.kw_defaults[j] is not None)])
 return ar
def sig(a):return inspect.Signature([P(n,k,default=None if d else P.empty) for n,k,d in a])
def good(a,c):
 try:sig(a).bind(*([None]*c[0]),**dict.fromkeys(c[1]));return True
 except TypeError:return False
def names(n):
 r=[]
 for x in A.walk(n):
  if isinstance(x,(A.ClassDef,*F)):r.append(x.name)
  if isinstance(x,A.Name) and isinstance(x.ctx,(A.Store,A.Del)):r.append(x.id)
  if isinstance(x,A.alias):r.append(x.asname or x.name.split('.')[0])
  if isinstance(x,A.arg):r.append(x.arg)
  if isinstance(x,(A.ExceptHandler,A.MatchAs,A.MatchStar)):r.append(x.name)
  if isinstance(x,A.MatchMapping):r.append(x.rest)
 return Counter(r)
def defs(m):return {d.name:d for d in m.body if isinstance(d,F) and not d.decorator_list and not d.name.startswith('__') and m.count[d.name]==1 and not m.count['*'] and not any(p[0].startswith('__') for p in shape(d))}
def link(f,g,i):
 if not i.module:return False
 path=f[:-3].removesuffix('/__init__').split('/'); tar=i.module.split('.')
 if i.level:return g.split('/')[:-i.level]+tar==path
 return path[-len(tar):]==tar
def sites(m,f,g,name):
 if not m or m.count['*']:return []
 if f==g:ref=name
 else:
  imp=[a.asname or a.name for i in m.body if isinstance(i,A.ImportFrom) and link(f,g,i) for a in i.names if a.name==name]
  if len(imp)!=1:return []
  ref=imp[0]
 if m.count[ref]!=1:return []
 r=[]
 for x in m.calls.get(ref,[]):
  d=x
  while hasattr(d,'parent') and not isinstance(d,F):d=d.parent
  if not isinstance(d,F) or d.name in [name,ref] or d.name.startswith('__') or d.name!='_' and d.name.startswith('test_') and len(d.name)>95:continue
  # explicitly in body, not an annotation/decorator/default
  b=x
  while b.parent is not d:b=b.parent
  if b not in d.body:continue
  if any(isinstance(t,A.Starred) for t in x.args) or any(t.arg is None for t in x.keywords):continue
  typed=d.returns is not None or any(y.annotation for y in A.walk(d.args) if isinstance(y,A.arg))
  r.append([ref,d.name,typed,x.lineno,x.col_offset,[len(x.args),[t.arg for t in x.keywords]]])
 return sorted(r,key=lambda s:s[3:5])
class Reader:
 def __init__(self,p):
  self.repo='mine/'+p.split('/')[1]; self.b=sp.Popen(['git','-C',self.repo,'cat-file','--batch'],stdin=sp.PIPE,stdout=sp.PIPE)
 @functools.lru_cache(maxsize=64)
 def raw(self,h):
  self.b.stdin.write(h.encode()+b'\n'); self.b.stdin.flush(); b=self.b.stdout; s=b.read(int(b.readline().split()[2]));b.read(1);return s if len(s)<160000 else b''
 @functools.lru_cache(maxsize=8)
 def parse(self,h):
  try:m=A.parse(self.raw(h))
  except (SyntaxError,ValueError,RecursionError):return None
  m.count=names(m);m.calls={}
  for x in A.walk(m):
   for y in A.iter_child_nodes(x):y.parent=x
   if isinstance(x,A.Call) and isinstance(x.func,A.Name):m.calls.setdefault(x.func.id,[]).append(x)
  return m

def mine(p,t):
 root=p.split('/')[1]; rd=Reader(p); seen=set(); done=set(); out=open('found/'+root,'w');n=0
 def send(cs,f,blob,name,a,b,g,caller,before,after):
  nonlocal n
  print(json.dumps(dict(repo=p,commits=cs,path=f,blobs=blob,name=name,old=a,new=b,file=g,source=caller,before=before,after=after)),file=out,flush=True);done.add(name);seen.add(cs[0]); n+=1
 if t=='cf':
  head=sp.check_output(['git','-C',rd.repo,'rev-parse','HEAD'],text=True).strip()
  ls=[(l.split('\t')[1],l.split('\t')[0].split()[2]) for l in sp.check_output(['git','-C',rd.repo,'ls-tree','-r',head],text=True).splitlines() if re.search(r'\t[\w/.-]+\.py$',l)]
  ds={};imports=[]
  for f,h in ls:
   m=rd.parse(h)
   if not m:continue
   for i in m.body:
    if isinstance(i,A.ImportFrom) and i.module:imports.append((f,h,i.module.split('.')[-1],[j.name for j in i.names]))
   for name,d in defs(m).items():
    a=shape(d)
    if not a or not any(k in (1,3) for _,k,_ in a) or not valid(a):continue
    ds.setdefault((f[:-3].removesuffix('/__init__').split('/')[-1],name),[]).append((f,h,a,d.lineno))
    s=[c for c in sites(m,f,f,name) if good(a,c[-1])]
    if s:send([head],f,[h,d.lineno],name,a,None,f,h,s,None)
   if n>100:break
  for g,k,mod,aliases in imports:
   if n>200:break
   for name in aliases:
    for f,h,a,line in ds.get((mod,name),[]):
     if f==g:continue
     s=[c for c in sites(rd.parse(k),f,g,name) if good(a,c[-1])]
     if s:send([head],f,[h,line],name,a,None,g,k,s,None)
 else:
  for z,l in enumerate(open('pairs/'+root)):
   if n>=24 or z>=4500:break
   cs,f,nd,hs=json.loads(l)
   if cs[0] in seen or f.endswith('/__init__.py'):continue
   u,v=hs[f]
   if not any(('def '+x+'(').encode() in rd.raw(u) and ('def '+x+'(').encode() in rd.raw(v) for x in nd if x not in done):continue
   tmp=[rd.parse(y) for y in (u,v)]
   if not all(tmp):continue
   m,w=map(defs,tmp)
   for name in nd:
    if name not in m or name not in w or name in done:continue
    a,b=shape(m[name]),shape(w[name]);
    if a==b or not valid(a) or not valid(b):continue
    for g,(h,k) in [(f,[u,v])]+[(g,x) for g,x in hs.items() if f!=g and name.encode() in rd.raw(x[0]) and name.encode() in rd.raw(x[1])]:
     s=sites(rd.parse(h),f,g,name)
     if not any(good(a,c[-1]) and not good(b,c[-1]) for c in s):continue
     y=sites(rd.parse(k),f,g,name)
     if not y or len(s)!=len(y) or [c[:2] for c in s]!=[c[:2] for c in y] or not all(good(a,c[-1]) for c in s) or not all(good(b,c[-1]) for c in y):continue
     send(cs,f,[u,v,m[name].lineno,w[name].lineno],name,a,b,g,[h,k],s,y);break
    if cs[0] in seen:break
 print(p,n)
def valid(a):return len(a)<=18 and not ({0,4}<={k for _,k,_ in a})
if __name__=='__main__':mine(sys.argv[2],sys.argv[1])
