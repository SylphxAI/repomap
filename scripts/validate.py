import json,sys,statistics
for f in sys.argv[1:]:
 data=json.load(open(f)); assert data['complete'];assert [r['files'] for r in data['runs']]==[512,4096]; print(f,data['binary'])
 for r in data['runs']:
  assert len(r['outcomes'])==24
  for i,t in enumerate(r['outcomes']):
   assert t['turn']==i and t['broken']==(i%2==0) and t['code']==int(t['broken']); assert not t['mcp'].get('isError')
   a=t['cli']; assert a==json.loads(t['mcp']['content'][0]['text']); assert a['tests']==['test_account.py']; assert a['targets']==['function compute_fee (calc.py:1)']; assert a['verification']['diagnostics']==([{'file':'account.py','column':20,'line':4,'kind':'arity','detail':'compute_fee expects 2 positional arguments, found 1 (calc.py:1)'}] if i%2==0 else [])
  for k in ['cli_ms','mcp_ms']:
   m=[t[k] for t in r['outcomes']]; print(r['files'],k,'correct',len(m),'under 50ms',sum(v<50 for v in m),'p50',round(statistics.median(m),3),'max',round(max(m),3))
