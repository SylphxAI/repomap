import os,sys,subprocess as sp, tempfile, time,signal,hashlib,random,json,ctypes as ct,errno,itertools
from pathlib import Path
D=Path(__file__).resolve().parent
ROOT=D.parent
BIN=ROOT/'tools/bin';MOD=ROOT/'tools/node_modules'
BUDGET=20
SLOTS=14
TOOLS='baseline candidate ty pyright mypy pyrefly basedpyright zuban'.split()
def offline():
 c=ct.CDLL('libseccomp.so.2'); c.seccomp_init.restype=ct.c_void_p
 ctx=ct.c_void_p(c.seccomp_init(0x7fff0000));assert ctx
 for n in ['connect','bind','listen','sendto','sendmsg','sendmmsg']:
  syscall=c.seccomp_syscall_resolve_name(n.encode());assert syscall>=0
  assert not c.seccomp_rule_add(ctx,0x50000|errno.EPERM,syscall,0)
 assert not c.seccomp_load(ctx)
def commands(tool,here,files):
 if tool in TOOLS[:2]:return [ROOT/tool,'impact','--changed','--json']
 if tool in ('pyright','basedpyright'):return ['node',MOD/tool/'index.js','--project',here/'pyrightconfig.json','--outputjson',*files]
 if tool=='mypy':return [BIN/tool,'--python-version','3.11','--no-site-packages','--check-untyped-defs','--output','json',*files]
 if tool=='ty':return [BIN/tool,'check','--python-version','3.11','--output-format','sarif',*files]
 if tool=='pyrefly':return [BIN/tool,'check','--python-version','3.11','--skip-interpreter-query','--preset','default','--check-unannotated-defs','--output-format','json',*files]
 if tool=='zuban':return [BIN/tool,'check','--python-version','3.11','--check-untyped-defs','--show-error-codes','--show-column-numbers','--no-pretty',*files]
 raise ValueError
def timeout(*_):raise TimeoutError
def measure(cmd,env,wd,rem):
 with tempfile.TemporaryFile() as out,tempfile.TemporaryFile() as err:
  to=False;t=time.monotonic_ns(); wall=time.time_ns(); p=sp.Popen(cmd,cwd=wd,stdin=sp.DEVNULL,stdout=out,stderr=err,env=env,start_new_session=True)
  try:
   signal.setitimer(signal.ITIMER_REAL,max(0.001,rem-(time.monotonic_ns()-t)/1e9));_,st,r=os.wait4(p.pid,0)
  except TimeoutError:
   to=True;os.killpg(p.pid,signal.SIGKILL);_,st,r=os.wait4(p.pid,0)
  finally:signal.setitimer(signal.ITIMER_REAL,0)
  ns=time.monotonic_ns()-t;p.returncode=os.waitstatus_to_exitcode(st);out.seek(0);err.seek(0)
  return dict(t=wall,ns=ns,cpu=r.ru_utime+r.ru_stime,rss=r.ru_maxrss,code=p.returncode,timeout=to,out=out.read().decode(),err=err.read().decode(),cmd=list(map(str,cmd)))
def game(e,tool):
 with tempfile.TemporaryDirectory(prefix='binding-') as td:
  r=Path(td); config={'pythonVersion':'3.11','typeCheckingMode':'standard','analyzeUnannotatedFunctions':True,'reportCallIssue':'error'}
  if tool in ('pyright','basedpyright'):(r/'pyrightconfig.json').write_text(json.dumps(config))
  prod=tool in TOOLS[:2]; jobs=[]
  for phase in (['after'] if prod else ['before','after']):
   wd=r/phase;wd.mkdir();home=r/(phase+'-home');home.mkdir();
   env=dict(HOME=str(home),TMPDIR=str(home),PATH='/usr/bin:/bin',LC_ALL='C.UTF-8',TZ='UTC',PYTHONHASHSEED='0',PYTHONNOUSERSITE='1',PYTHONDONTWRITEBYTECODE='1',PYTHONSAFEPATH='1',GIT_CONFIG_NOSYSTEM='1',GIT_CONFIG_GLOBAL='/dev/null',REPOMAP_EMBED='0',RAYON_NUM_THREADS='1',NO_COLOR='1')
   def git(*args):return sp.check_output(['git',*args],cwd=wd,env=env,stderr=sp.STDOUT)
   def populate(src):
    for f,txt in src.items():
     assert f in ('client.py','api.py','other.py');(wd/f).write_text(txt)
   if prod:
    git('init','-q','-b','main');populate(e['before']);git('add','.');git('-c','user.name=Kyle Tse','-c','user.email=hi@kylet.se','commit','-qm','before')
   populate(e[phase]);jobs.append((phase,commands(tool,r,sorted(e[phase])),env,wd))
  for state in ['cold','warm']:
   runs={};rem=BUDGET
   for phase,cmd,env,wd in jobs:
    if rem<=0:break
    z=measure(cmd,env,wd,rem);runs[phase]=z;rem-=z['ns']/1e9
    assert all((wd/f).read_text()==txt for f,txt in e[phase].items())
   yield dict(id=e['id'],tool=tool,state=state,runs=runs,cpu=sorted(os.sched_getaffinity(0)))
def worker(slot,es,smoke):
 os.sched_setaffinity(0,{slot+2});signal.signal(signal.SIGALRM,timeout);offline()
 for i in range(slot,len(es),SLOTS):
  e=es[i];order=TOOLS[i%8:]+TOOLS[:i%8]
  with open(D/('smoke' if smoke else 'raw')/e['id'],'x') as out:
   for tool in order:
    if tool=='candidate' and smoke:continue
    for row in game(e,tool):print(json.dumps(row,separators=(',',':')),file=out,flush=True)
if __name__=='__main__':
 smoke=sys.argv[1:]==['smoke'];assert smoke or sys.argv[1:]==['contest'];(D/('smoke' if smoke else 'raw')).mkdir()
 if smoke:
  def s(params):return {'api.py':f'def demo({params}):\n    pass\n','client.py':'from api import demo\n\ndef check():\n    demo(2); demo(x=1)\n    demo(unknown=1)\n    demo(1,x=2)\n    demo()\n    demo(1,2,3)\n    demo(y=1)\n'}
  es=[dict(id=str(j),before=s('x=0'),after=s(q)) for j,q in enumerate(['y, /, q','*, x','y','x, /','x, y, *args'])]
 else:
  sp.run(['sha256sum','-c','SEAL'],cwd=D,check=True);es=list(map(json.loads,open(D/'inputs')));random.Random(4704).shuffle(es)
 pids=[]
 for slot in range(min(SLOTS,len(es))):
  pid=os.fork()
  if pid==0:worker(slot,es,smoke);os._exit(0)
  pids.append(pid)
 codes=[os.waitpid(p,0)[1] for p in pids];print(codes);assert not any(codes)
