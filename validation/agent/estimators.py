"""Paired estimator repairs. Run from validation/agent; see ESTIMATORS.md."""
import ast
import collections
import itertools
import json
import os
import re
import subprocess
import sys
import time
from pathlib import Path

import trials as api
from judge import value
from policies import fixture

FILES, TICKETS, CHECKS = fixture()
ARMS = ['prior', 'rg', 'candidate', 'windows']
BINS = dict(api.BINS, windows=api.BINS['rg'])
OUT = api.OUT


def retrieve(i, arm, query):
    start = time.monotonic()
    root = OUT/arm
    row = dict(id=i, arm=arm, query=query, paths=[], spans=[])
    try:
        terms = sorted(set(query.lower().split()))
        if arm in ('rg','windows'):
            args = ['--no-config', '-inF', '--sort', 'path', '-g', '*.py']
            for term in terms:
                args += ['-e', term]
            args += ['.']
        else:
            args = ['search', query, '--limit', '12', '--json', '--root', str(root)]
        home = OUT/(arm+'-home')
        home.mkdir(exist_ok=True)
        row['cmd'] = [BINS[arm], *args]
        p = subprocess.run(row['cmd'], cwd=root, env={'HOME':str(home), 'PATH':'/usr/bin:/bin',
                           'REPOMAP_EMBED':'0'}, capture_output=True, text=True, timeout=30)
        row.update(stdout=p.stdout, stderr=p.stderr, status=p.returncode)
        spans = row['spans']
        if arm in ('rg','windows') and p.returncode in (0,1):
            hits = collections.defaultdict(list)
            for line in p.stdout.splitlines():
                path, n, _ = line.split(':',2)
                hits[path.removeprefix('./')].append(int(n))
            ranked = sorted(hits, key=lambda s: (-sum(t in FILES[s].lower() for t in terms),s))
            for path in ranked[:2]:
                size = len(FILES[path].splitlines())
                if arm == 'rg':
                    spans.append([path,1,size])
                else:
                    for n in hits[path]:
                        lo, hi = max(1,n-4), min(size,n+4)
                        if spans and spans[-1][0] == path and spans[-1][2]+1 >= lo:
                            spans[-1][2] = hi
                        else:
                            spans.append([path,lo,hi])
        else:
            p.check_returncode()
            for hit in json.loads(p.stdout)['hits']:
                symbol = hit.get('symbol')
                if not symbol:
                    continue
                span = [hit['file'],symbol['line'],symbol['end']]
                if span not in spans:
                    spans.append(span)
                if len(spans) == 4:
                    break
        blocks = []
        for path, lo, hi in spans:
            assert path in FILES
            lines = (root/path).read_text().splitlines()[lo-1:hi]
            blocks.append(path+'\n'+'\n'.join(lines))
            row['paths'].append(path)
        row['context'] = '\n\n'.join(blocks)
    except Exception as e:
        row['error'] = str(e)
    row['ms'] = api.elapsed(start)
    return api.record(row)


def visible(t, search):
    path = t['target']
    pos = FILES[path].splitlines().index(f"def {t['function']}({CHECKS[t['id']][0]}):")+1
    return any(s == path and lo <= pos and hi >= pos+2 for s,lo,hi in search.get('spans',[]))


def grade(t, text, seen):
    m = re.fullmatch(r'([a-z]+\.py):\s*([a-z_]+):\s*(?:return\s+)?([^\n]{1,180})', text.strip())
    if not m:
        return 'format'
    if (m[1],m[2]) != (t['target'],t['function']):
        return 'wrong location'
    if not seen:
        return 'unseen definition'
    args, oracle = CHECKS[t['id']]
    names = args.split(', ')
    grid = list(range(26))+[49,50,51,99,100,101,199,200,201,719,720,721,999]
    try:
        tree = ast.parse(m[3],mode='eval').body
        if len(list(ast.walk(tree))) > 50:
            return 'complexity'
        for pair in itertools.product(grid, repeat=2):
            result = value(tree,dict(zip(names,pair)))
            expected = oracle(*pair)
            if type(result) is not type(expected) or result != expected:
                return 'hidden test'
    except (SyntaxError, ValueError, ArithmeticError, TypeError, KeyError, RecursionError):
        return 'invalid expression'
    return 'pass'


def run():
    OUT.mkdir(parents=True, exist_ok=True)
    model = Path(os.environ.get('MODEL_FILE','.local/coder15.gguf'))
    manifest = dict(refs=api.REFS, binaries={k:api.digest(v) for k,v in BINS.items()},
                    scripts={k:api.digest(k) for k in ('serve.sh','issues.py','trials.py','judge.py','estimators.py','policies.py')},
                    model=api.digest(model), python=sys.version, tickets=TICKETS,
                    server=json.load(api.HTTP.open(api.URL+'/v1/models', timeout=5))['data'][0]['meta'])
    target = OUT/'manifest.json'
    if target.exists():
        assert manifest == json.loads(target.read_text())
    else:
        target.write_text(json.dumps(manifest, indent=2)+'\n')
    for arm in ARMS:
        root = OUT/arm
        root.mkdir(exist_ok=True)
        for name, src in FILES.items():
            if not (root/name).exists():
                (root/name).write_text(src)
            assert (root/name).read_text() == src
    previous = [json.loads(line) for line in api.EVENTS.read_text().splitlines()] if api.EVENTS.exists() else []
    calls = {(r['id'],r['arm']):r for r in previous if 'request' in r}
    searches = {(r['id'],r['arm']):r for r in previous if 'query' in r}
    done = {(r['id'],r['arm']) for r in previous if 'verdict' in r}
    for t in TICKETS:
        i = t['id']
        messages = [dict(role='system', content='You maintain a Python service. Follow the requested output format exactly.'),
                    dict(role='user', content='Issue: '+t['issue']+'\nGenerate a single concise code search query to find the faulty definition. Reply only with keywords or an identifier on one line.')]
        q = calls.get((i,'query')) or api.chat(i, 'query', messages, 40)
        query = ' '.join(re.findall('[A-Za-z0-9_]+', q.get('answer','')))
        for arm in ARMS[i%4:]+ARMS[:i%4]:
            if (i,arm) in done:
                continue
            search = searches.get((i,arm)) or (retrieve(i, arm, query) if query else {})
            costs = [q]
            seen = visible(t,search)
            if not query:
                verdict = 'query failure'
            elif 'error' in search:
                verdict = 'search failure'
            else:
                prompt = ('Search results:\n'+search['context']+'\nIssue: '+t['issue']+
                          '\nReplace the faulty return expression. Inputs are nonnegative integers. Use only parameters, integer literals, + - * // % comparisons and or min(a,b) max(a,b). Reply with exactly one line: filename: function: expression\nExample: shop.py: price: x + 1')
                fix = calls.get((i,arm)) or api.chat(i, arm, messages + [dict(role='assistant', content=q['answer']), dict(role='user', content=prompt)], 80)
                costs.append(fix)
                verdict = 'fix failure' if 'error' in fix else grade(t, fix['answer'], seen)
            tokens = {k:sum(c['usage'][k] for c in costs) for k in ('prompt_tokens','completion_tokens','total_tokens')} if all('usage' in c for c in costs) else None
            api.record(dict(id=i, arm=arm, verdict=verdict, retrieved=seen, tokens=tokens,
                            ms=round(sum(c['ms'] for c in costs)+search.get('ms',0), 3)))
            print(i, arm, verdict, tokens, flush=True)


def summarize():
    events = [json.loads(line) for line in api.EVENTS.read_text().splitlines()]
    calls = [e for e in events if 'request' in e]
    print('physical calls', len(calls), 'missing usage', sum('usage' not in e for e in calls))
    for arm in ['physical',*ARMS]:
        rows = [e for e in events if 'verdict' in e and e['arm']==arm]
        uses = [e.get('usage') for e in calls] if arm=='physical' else [e['tokens'] for e in rows]
        print(arm, 'tokens',{k:sum(u[k] for u in uses) for k in ('prompt_tokens','completion_tokens','total_tokens')} if all(uses) else 'incomplete')
        if rows:
            print('n',len(rows),'passed ids',[e['id'] for e in rows if e['verdict']=='pass'],
                  'retrieved',sum(e['retrieved'] for e in rows),'outcomes',dict(collections.Counter(e['verdict'] for e in rows)))


if __name__ == '__main__':
    if '--summary' not in sys.argv:
        run()
    summarize()
