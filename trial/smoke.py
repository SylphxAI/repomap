import json
from pathlib import Path
import subprocess as sp
import tempfile
import sys


def smoke(engine):
    with tempfile.TemporaryDirectory() as work:
        d = Path(work)
        src = d/'input'
        src.mkdir()
        (src/'service.ts').write_text('export function readMessage(id:string):string {return "msg:" + id;}\n')
        (src/'use.py').write_text('def get_message(x):\n    return str(x)\n')
        (src/'main.js').write_text('export function format(msg){return msg.trim()}\n')
        mount = []
        if engine in ('v2','candidate'):
            mount = ['-v', f'{Path(engine).resolve()}:/engine:ro','-v',f'{Path("models").resolve()}:/tmp/user/.cache/sylphx/models:ro']
        req = [dict(query='readMessage'),dict(query='otherMessage',buffer=dict(path='service.ts',source='export function otherMessage(x:string) {return x;}\n'))]
        res = sp.run(['docker','run','--rm','--network=none','--cap-drop=ALL','--security-opt=no-new-privileges',
                      '--user',str(d.stat().st_uid),'-v',f'{src}:/input',*mount,'-i','trial',engine,'/input'],
                     input=''.join(json.dumps(x)+'\n' for x in req),text=True,stdout=sp.PIPE,check=True,timeout=180)
        print(engine,res.stdout[:1200],flush=True)
        rows = list(map(json.loads,res.stdout.splitlines()))
        assert len(rows)==3 and all('paths' in r for r in rows[1:])


for engine in sys.argv[1:]:
    smoke(engine)
