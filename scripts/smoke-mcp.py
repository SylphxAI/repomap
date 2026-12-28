"""Exercise the packaged transports. Wait for the matching RPC, not a timer."""
import json
import subprocess
import sys

from bench_shared import Reader

name, *command = sys.argv[1:]
with subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True) as server:
    client = Reader(server)
    if name == 'legacy':
        client.send({'jsonrpc': '2.0', 'id': 2, 'method': 'tools/call',
                     'params': {'name': 'codebase_search', 'arguments': {'query': 'verifyToken'}}})
        reply = next(r for line in server.stdout if (r := json.loads(line)).get('id') == 2)
        if not ('error' in reply or reply['result']['isError']):
            raise AssertionError(reply)
    else:
        tools = client.call('tools/list', {})['result']['tools']
        if not ('impact' in {tool['name'] for tool in tools}):
            raise AssertionError
        args, expected = {'search': ({'query': 'pagerank'}, 'pagerank'), 'impact': ({'target': 'decode'}, 'verifyToken')}[name]
        result = client.call('tools/call', {'name': name, 'arguments': args})['result']
        if not (not result.get('isError') and expected in json.dumps(result['content'])):
            raise AssertionError(result)
    client.close()
    if not (server.returncode == 0):
        raise AssertionError(server.returncode)
