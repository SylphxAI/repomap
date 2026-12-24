from extract import *
import concurrent.futures as cf
from pathlib import Path
rows=list(map(json.loads,open('hold/origins')))
def validate(row):
 e=row['source']; c=e['commits']; h=len(c)==2; name=e['name']; repo='mine/'+e['repo'].split('/')[1]; g=lambda *args:sp.check_output(['git','-C',repo,*args]);
 if h:assert g('rev-parse',c[0]+'^').decode().strip()==c[1]
 for i,v in enumerate(reversed(c)):
  module,caller=[g('rev-parse',v+':'+p).decode().strip() for p in (e['path'],e['file'])]
  assert module==e['blobs'][i] and caller==(e['source'][i] if h else e['source'])
  rd=Reader(e['repo']); d=defs(rd.parse(module))[name]
  assert d.lineno==e['blobs'][len(c)+i] and shape(d)==e['new' if i else 'old']
  assert all(q in sites(rd.parse(caller),e['path'],e['file'],name) for q in e['after' if i else 'before']);rd.b.stdin.close();rd.b.wait()
 return row['id']
with cf.ThreadPoolExecutor(8) as pool:
 for x in pool.map(validate,rows):print(x,'OK')
