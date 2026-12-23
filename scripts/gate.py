"""No sleeps between filesystem edits and impact calls. Full receipts for success and stale responses."""
import hashlib,json,os,sys,time,tempfile,subprocess
from pathlib import Path
from bench_search import Mcp
binary=Path(sys.argv[1]).resolve()
dest=Path(sys.argv[2])
def digest(p):return hashlib.sha256(p.read_bytes()).hexdigest()
def collect(root,files,n):
    tree=root/'src'
    tree.mkdir()
    for i in range(files-3):
        (tree/f'math{i}.py').write_text(f'def transform_{i}(x):\n    return x + {i}\n')
    calc=tree/'calc.py'
    calc.write_text('def compute_fee(total):\n    return total // 20\n')
    (tree/'account.py').write_text('from calc import compute_fee\n\ndef invoice(total):\n    return total + compute_fee(total)\n')
    (tree/'test_account.py').write_text('from account import invoice\n\ndef test_total():\n    assert invoice(20)==21\n')
    env=dict(PATH=os.environ['PATH'],REPOMAP_CACHE_DIR=str(root/'cache'),RAYON_NUM_THREADS='4',REPOMAP_EMBED='0',HOME=str(root),GIT_CONFIG_GLOBAL='/dev/null',GIT_CONFIG_NOSYSTEM='1',REPOMAP_NO_STAR_HINT='1')
    def cli(*args):
        return subprocess.run(args,cwd=tree,env=env,capture_output=True,text=True,timeout=90)
    for args in [['init','-q'],['add','.'],['-c','user.name=fixture','-c','user.email=fixture@example.invalid','-c','core.hooksPath=/dev/null','commit','-qm','baseline']]:
        cli('git',*args).check_returncode()
    indexed=cli(binary,'index','--snapshot',root/'snapshots','--json')
    indexed.check_returncode()
    details=json.loads(indexed.stdout)
    assert details['files']==files
    snapshot=Path(details['snapshot'])
    original=digest(snapshot)
    env['REPOMAP_BASE']=str(snapshot)
    client=Mcp(tree,env,binary)
    try:
        client.search('compute_fee')
        outcomes=[]
        for j in range(n):
            inputs='total, rate' if j%2==0 else 'total'
            calc.write_text(f'def compute_fee({inputs}):\n    return total // {j+21}\n')
            start=time.perf_counter()
            m=client.call('tools/call',{'name':'impact','arguments':{'changed':True,'format':'json'}})['result']
            ms=(time.perf_counter()-start)*1000
            row=dict(turn=j,mcp=m,mcp_ms=ms,broken=j%2==0)
            start=time.perf_counter()
            c=cli(binary,'impact','--changed','--json')
            row.update(cli_ms=(time.perf_counter()-start)*1000,cli=json.loads(c.stdout),code=c.returncode)
            outcomes.append(row)
    finally:
        client.close()
    assert digest(snapshot)==original
    return dict(snapshot=original,files=files,outcomes=outcomes)
d=dict(binary=digest(binary),runs=[],complete=False)
for count in list(map(int,sys.argv[3:])) or [512,4096]:
    with tempfile.TemporaryDirectory() as folder:
        d['runs'].append(collect(Path(folder).resolve(),count,24 if count>=512 else 4))
        dest.write_text(json.dumps(d))
d['complete']=True
dest.write_text(json.dumps(d))
