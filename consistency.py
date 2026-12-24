"""Accuracy reproducibility from receipts. Includes panel-level paired wins/losses."""
from score import *
rows=read();zs=list(map(json.loads,open('scores')));assert zs==list(rows.values())
for t in T:
 for p in 'HCD':
  ids=[i for i in L if i.startswith(p)]
  change=collections.Counter(); examples={}; abstain=[]; others=[]
  for i in ids:
   a,b=[rows[i,t,s] for s in S]
   for k in set(a)-{'ns','after_ns','rss','state'}:
    if a[k]!=b[k]:change[k]+=1;examples.setdefault(k,i)
   if b['explicit'] or b['fail']:abstain.append(i)
   if any(x.startswith('!') for x in b['pred']):others.append(i)
  print(t,p,'cold vs warm',dict(sorted(change.items())),dict(sorted(examples.items())),'abstain/fail',len(abstain),abstain[:3],'offsites',len(others),others[:3])
for p in 'HC':
 for st in S:
  for t in T:
   r=[z for z in zs if z['tool']==t and z['state']==st and z['id'].startswith(p)]
   assert len(r)==200
   for z in r:
    exp=set(z['expected']);pred=set(z['pred']);i=z['id']
    assert (z['tp'],z['fp'],z['fn'])==(len(exp&pred),len(pred-exp),len(exp-pred))
    assert z['exact']==(pred==exp and not any((z['under'],z['explicit'],z['fail'])))
    assert z['clear']==(not any((pred,z['explicit'],z['fail'])))
   for suf in 'BR':
    q=[x for x in r if x['id'].endswith(suf)];assert len(q)==100
    paired=collections.Counter((rows[z['id'],'candidate',st]['exact'],z['exact']) for z in q)
    if t!='candidate':print(p,st,t,suf,'candidate only / both / rival only / neither',*[paired[k] for k in [(True,False),(True,True),(False,True),(False,False)]])
