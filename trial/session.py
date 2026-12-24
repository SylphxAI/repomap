"""Private worker, one process tree per clean session. Only receives current request."""
import importlib
import json
import os
import subprocess as sp
import sys
import time
from contextlib import redirect_stdout
from pathlib import Path

sys.path.insert(0,'/opt/trial')


class Mcp:
    def __init__(self, root):
        self.p = sp.Popen(['/engine','mcp','--root',root],stdin=sp.PIPE,stdout=sp.PIPE)
        self.i = 0
        self.call('initialize',dict(protocolVersion='2025-06-18',capabilities={},clientInfo=dict(name='trial', version='1')))
        self.send(dict(jsonrpc='2.0',method='notifications/initialized'))

    def send(self,m):
        self.p.stdin.write(json.dumps(m,ensure_ascii=False,separators=(',',':')).encode()+b'\n')
        self.p.stdin.flush()

    def call(self,method,params):
        self.i += 1
        self.send(dict(jsonrpc='2.0',id=self.i,method=method,params=params))
        while line := self.p.stdout.readline():
            m = json.loads(line)
            if m.get('id')==self.i:
                if 'error' in m:
                    raise RuntimeError('rpc')
                return m['result']
        raise EOFError

    def context(self,q,buffer):
        args = dict(query=q,limit=10)
        if engine=='candidate':
            args['live'] = True
            if buffer:
                args['buffer'] = buffer
        else:
            args['format'] = 'json'
        result = self.call('tools/call',dict(name='context',arguments=args))
        if result.get('isError'):
            raise RuntimeError('tool')
        text = result['content'][0]['text']
        value = json.loads(text)
        if engine=='candidate':
            return [x['file'] for x in value['hits']],text
        return [x['anchor']['path'] for x in value['targets']],text


def measure(request):
    start = time.perf_counter_ns()
    try:
        q = request['query']
        buffer = request.get('buffer')
        changed = buffer['path'] if buffer else None
        if changed and engine!='candidate':
            (root/changed).write_bytes(buffer['source'].encode())
        if isinstance(adapter,Mcp):
            paths, body = adapter.context(q,buffer)
        else:
            paths, body = adapter.query(q,changed)
        return dict(ns=time.perf_counter_ns()-start,paths=paths,body=body)
    except Exception as e:
        return dict(error=type(e).__name__)


if __name__=='__main__':
    engine = sys.argv[1]
    root = Path(sys.argv[2])
    Path.home().mkdir(parents=True,exist_ok=True)
    loading = time.perf_counter_ns()
    with redirect_stdout(sys.stderr):
        modules = {'rg':'lexical','aider':'aider_map','scip':'scip_index'}
        adapter = importlib.import_module(modules[engine]).Adapter(root) if engine in modules else Mcp(root)
    print(json.dumps(dict(init_ns=time.perf_counter_ns()-loading)))
    for line in sys.stdin:
        with redirect_stdout(sys.stderr):
            result = measure(json.loads(line))
        print(json.dumps(result,separators=(',',':')))
