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
        assert 'error' in reply or reply['result']['isError'], reply
    else:
        tools = client.call('tools/list', {})['result']['tools']
        assert 'impact' in {tool['name'] for tool in tools}
        args, expected = {'search': ({'query': 'pagerank'}, 'pagerank'), 'impact': ({'target': 'decode'}, 'verifyToken')}[name]
        result = client.call('tools/call', {'name': name, 'arguments': args})['result']
        assert not result.get('isError') and expected in json.dumps(result['content']), result
    client.close()
    assert server.returncode == 0, server.returncode
