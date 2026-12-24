"""Post hoc tail sensitivity from scores only; no change to the registered rule.
Cross-check the best-rival warm p99 interval using full expansion of draws."""
import json,csv,random,collections
from pathlib import Path
D=Path(__file__).resolve().parent
rows=[z for z in map(json.loads,open(D/'scores')) if z['state']=='warm']
for p in 'HC':
 panel=[z for z in rows if z['id'].startswith(p)]
 tools=sorted({z['tool'] for z in panel}-{'baseline','candidate'})
 projects=sorted({z['repo'] for z in panel}); assert len(projects)==10
 blocks={}
 for t in tools+['candidate']:
  for proj in projects:
   g=[z for z in panel if z['repo']==proj and z['tool']==t];assert len(g)==20
   blocks[t,proj]=([z['ns'] for z in g],sum(z['exact'] for z in g if z['id'].endswith('B')))
 def observed(t,ps):
  times,correct=zip(*(blocks[t,j] for j in ps));a=sorted(sum(times,[]));assert len(a)==200
  return sum(correct),-a[197]
 def check(ps):
  exact,neg=observed('candidate',ps)
  top=max((*observed(t,ps),t) for t in tools)
  assert top[0]==exact==100
  return top[1]-neg,top[2]
 v,t=check(projects);print(p,'observed ns, best rival',v,t)
 print('largest warm review latencies (ms)')
 for tool in ['candidate',t]:
  print(tool, sorted(((z['ns']/1e6,z['id']) for z in panel if z['tool']==tool),reverse=True)[:5])
 rng=random.Random(4704);d,op=zip(*(check(rng.choices(projects,k=10)) for _ in range(10000)))
 s=sorted(d);triple=[q/1e6 for q in [v,s[249],s[9749]]]
 line,=[r for r in csv.DictReader(open(D/'paired.csv')) if r['panel']==p and r['metric']=='p99_ms' and r['contrast']=='candidate-minus-best' and r['state']=='warm']
 assert triple==[float(line[k]) for k in ('point','lower','upper')]
 print('paired ms (point, 2.5%, 97.5%)',triple,'candidate lower/equal/higher draws',sum(x<0 for x in d),d.count(0),sum(x>0 for x in d),'best by draw',dict(sorted(collections.Counter(op).items())))
