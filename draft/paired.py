"""Paired cluster percentile intervals. Resample whole projects, preserving edits, states, tools."""
from score import *

def cost_tail(runs,col):
 return sorted(((z[col] or z['ns'],j) for j,g in enumerate(runs) for z in g),reverse=True)
def boot(p,rows):
 ids=[i for i in L if i.startswith(p)]
 ps=sorted({L[i]['repo'] for i in ids});assert len(ps)==10
 sources=[[i for i in ids if L[i]['repo']==j] for j in ps]
 assert all(len(s)==20 for s in sources)
 rand=random.Random(4704)
 # 10k paired draws, indexed in lexicographic project order
 draws=collections.Counter(tuple(sorted(rand.choices(range(10),k=10))) for _ in range(10_000))
 for st in S:
  A={};dist={};observed={}
  for t in T:
   blocks=[[rows[i,t,st] for i in s] for s in sources]
   m=[summary(g) for g in blocks];A[t]=([[r[k] for r in m] for k in ['exact','correct','tp','fp','fn','false_clear']],cost_tail(blocks,'ns'),cost_tail(blocks,'after_ns'),cost_tail(blocks,'rss'))
  def evaluate(t,ix,freq):
   ag,cost,after,rss=A[t];exact,ok,tp,fp,fn,clr=[sum(part[j] for j in ix) for part in ag]
   def tail(lookup,rank=3): # 99th percentile of 200 -> 3rd highest
    for v,j in lookup:
     rank-=freq[j]
     if rank<=0:return v
    raise Exception
   return (exact,ok,pct(tp,tp+fp),pct(tp,tp+fn),clr,tail(cost)/1e6,tail(after)/1e6,tail(rss,1))
  def record(ix):
   f=[ix.count(n) for n in range(10)]
   z={t:evaluate(t,ix,f) for t in T}
   # Also test against pointwise best non-RepoMap within each bootstrap sample;
   # exactness first and faster p99 tie break. Control non-inferiority vs ALL in report.
   z['best']=max([z[t] for t in T[2:]],key=lambda r:(r[0],-r[5]))
   for t,y in z.items():
    for k,x,r in zip(('exact_pp','control_pp','precision_pp','recall_pp','false_clear','p99_ms','after_p99_ms','peak_kib'),z['candidate'],y):
     yield (t,k),None if r is None or x is None else round(x-r,6) if t!='candidate' else x
  observed=dict(record(list(range(10))))
  for ix,n in draws.items():
   for k,v in record(ix):
    dist.setdefault(k,[])
    if v!=None:dist[k].extend([v]*n)
  for (t,k),x in observed.items():
   d=sorted(dist[t,k]);count=len(d)
   yield dict(panel=p,state=st,contrast='candidate' if t=='candidate' else 'candidate-minus-'+t,metric=k,point=x,n_defined=count,lower=d[249] if count==10000 else None,upper=d[9749] if count==10000 else None)
if __name__=='__main__':
 rows=read();csvout('paired.csv',itertools.chain(*(boot(p,rows) for p in 'HC')))
