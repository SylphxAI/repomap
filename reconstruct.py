"""Recreate exactly the projections from the pinned provenance (not a fresh mine)."""
from pathlib import Path
import tempfile,json,os,sys
from extract import *
d=Path(__file__).resolve().parent
rows=list(map(json.loads,open(d/'origins')))
assert len(rows)==len(set((row['source']['repo'],row['source']['name']) for row in rows))==200
assert len(set(e['source']['commits'][0] for e in rows[:100]))==100
with tempfile.TemporaryDirectory() as td:
 os.chdir(td);Path('hold').mkdir()
 # reuse the locked rendering code; no project files opened
 src=(d/'prepare.py').read_text()
 exec(src[:src.index('for i,p in enumerate(H):')])
 labs={e['id']:e for e in map(json.loads,open(d/'labels'))}
 for row in rows:
  k=row['id'];obj=row['source'];kind=labs[k+'B']['groups'][0]
  if k.startswith('C'):assert mutate(obj,kind)==obj['new']
  emit(obj,int(k[1:]),kind)
 exec(src[src.index('for i,(sig1,sig2,expression) in enumerate('):])
 for f in inputs,labels,provenance:
  f.close();assert (d/Path(f.name).name).read_bytes()==Path(f.name).read_bytes();print(f.name,'identical')
