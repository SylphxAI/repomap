"""Structural audit of the single-run archive; does not launch contestants."""
from score import *
subprocess.run(['sha256sum','-c','--quiet','LOCK','SEAL','RAW'],check=True)
assert {f.name for f in Path('raw').iterdir()}==set(L)
ids=list(L);random.Random(4704).shuffle(ids)
stats={};first={};ends=[0]*14
for j,i in enumerate(ids):
 slot=j%14;order=T[j%8:]+T[:j%8]
 rows=list(map(json.loads,open('raw/'+i)));assert [(r['tool'],r['state']) for r in rows]==list(itertools.product(order,S))
 cache={}
 for r in rows:
  t=r['tool'];assert i==r['id'] and r['cpu']==[slot+2]
  d=stats.setdefault(t,collections.Counter())
  assert list(r['runs'])==(['after'] if t in T[:2] else ['before','after'])
  for ph,z in r['runs'].items():
   assert z['t']>=ends[slot]-1000000;ends[slot]=z['t']+z['ns']
   d['stages']+=1;d['code '+str(z['code'])]+=1
   cmd=z['cmd']; assert cmd
   if t in T[:2]:assert Path(cmd[0]).name==t and cmd[1:]==['impact','--changed','--json']
   else:assert [x for x in cmd if x.endswith('.py')]==sorted(X[i][ph])
   if r['state']=='cold':cache[t,ph]=cmd
   else:assert cmd==cache[t,ph]
   if z['timeout']:d['timeout']+=1
   if z['err']:
    d['stderr']+=1;first.setdefault('stderr '+t,z['err'][:400])
   try:calls(t,z,i,ph)
   except Exception as e:
    d['inspect']+=1;first.setdefault('inspect '+t,(i,ph,str(e)[:400]))
   if t in T[:2]:
    obj=json.loads(z['out']);v=obj['verification'];d['checked']+=v['checked_calls'];d['skipped']+=v['skipped']
    if i.startswith('D'):continue
    sites={(s[0],s[1],s[2]) for s in L[i]['sites'] if s[-1]!='decoy'};d['expected coverage']+=len(sites)
    if t=='candidate':
     found=[(x['file'],x['line'],x.get('column')) for x in v.get('python_calls',[])+v['diagnostics']]
     d['located']+=len(found);d['unlocated']+=len(sites-set(found));d['extraneous']+=len(set(found)-sites)
     if sorted(sites)!=sorted(found) or len(found)!=v['checked_calls']:
      d['coverage mismatch']+=1;first.setdefault('mismatch '+t,(i,sorted(sites-set(found)),sorted(set(found)-sites)))
for t in T:print(t,dict(stats[t]))
for k in sorted(seen):print('rule',k,seen[k],examples[k])
for k in sorted(first):print(k,repr(first[k]))
