"""Run from validation/agent using Python 3.11+. Append-only per-call receipts."""
import collections
import hashlib
import json
import os
import re
import subprocess
import sys
import time
import urllib.request
from pathlib import Path
from issues import fixture
from judge import judge

URL = 'http://127.0.0.1:18340'
HTTP = urllib.request.build_opener(urllib.request.ProxyHandler({}))
BINS = {'prior': '/tmp/prior3840', 'candidate': '/tmp/candidate3840', 'rg': '/usr/bin/rg'}
REFS = {'prior': 'f1ae924b00324149ce53b9a07256b5a65618d17b',
        'candidate': '3a07d1cc9998318fe45db3f47f40586594bd0499'}
ARMS = list(BINS)
FILES, TICKETS = fixture()
OUT = Path(sys.argv[1]).resolve()
EVENTS = OUT/'raw.jsonl'


def digest(file):
    return hashlib.sha256(Path(file).read_bytes()).hexdigest()


def record(row):
    with EVENTS.open('a') as f:
        print(json.dumps(row), file=f, flush=True)
        os.fsync(f.fileno())
    return row


def elapsed(start):
    return round((time.monotonic()-start)*1000, 3)


def chat(i, arm, messages, limit):
    req = dict(model='local-coder', messages=messages, temperature=0, seed=3840+i, max_tokens=limit)
    row = dict(id=i, arm=arm, request=req, timestamp=time.time())
    start = time.monotonic()
    try:
        post = urllib.request.Request(URL+'/v1/chat/completions', json.dumps(req).encode(), {'Content-Type':'application/json'})
        with HTTP.open(post, timeout=120) as r:
            response = row['response'] = json.load(r)
        row['usage'] = response['usage']
        row['answer'] = response['choices'][0]['message']['content'].strip()
    except Exception as e:
        row['error'] = str(e)
    row['ms'] = elapsed(start)
    return record(row)


def retrieve(i, arm, query):
    root = OUT/arm
    row = dict(id=i, arm=arm, query=query, paths=[])
    start = time.monotonic()
    try:
        if arm == 'rg':
            terms = sorted(set(re.findall('[A-Za-z0-9_]+', query.lower())))
            args = ['--no-config', '-ilF', '--sort', 'path', '-g', '*.py']
            for term in terms:
                args += ['-e', term]
            args += ['.']
            if not terms:
                raise ValueError('no search terms')
        else:
            args = ['search', query, '--limit', '12', '--json', '--root', str(root)]
        row['cmd'] = [BINS[arm], *args]
        home = OUT/(arm+'-home')
        home.mkdir(exist_ok=True)
        p = subprocess.run(row['cmd'], cwd=root, env={'HOME':str(home), 'PATH':'/usr/bin:/bin',
                           'REPOMAP_EMBED':'0'}, capture_output=True, text=True, timeout=30)
        row.update(stdout=p.stdout, stderr=p.stderr, status=p.returncode)
        if arm == 'rg' and p.returncode in (0, 1):
            paths = [s.removeprefix('./') for s in p.stdout.splitlines()]
            paths.sort(key=lambda s: -sum(t in FILES[s].lower() for t in terms))
        else:
            p.check_returncode()
            paths = list(dict.fromkeys(hit['file'] for hit in json.loads(p.stdout)['hits']))
        row['paths'] = paths[:3]
        row['context'] = '\n'.join(name+'\n'+(root/name).read_text() for name in paths[:3] if name in FILES)
    except Exception as e:
        row['error'] = str(e)
    row['ms'] = elapsed(start)
    return record(row)


def run():
    OUT.mkdir(parents=True, exist_ok=True)
    manifest = dict(refs=REFS, binaries={k:digest(v) for k,v in BINS.items()},
                    scripts={k:digest(k) for k in ('serve.sh','issues.py','trials.py','judge.py')},
                    model=digest('.local/coder15.gguf'), python=sys.version, tickets=TICKETS,
                    server=json.load(HTTP.open(URL+'/v1/models', timeout=5))['data'][0]['meta'])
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
    previous = [json.loads(line) for line in EVENTS.read_text().splitlines()] if EVENTS.exists() else []
    calls = {(r['id'],r['arm']):r for r in previous if 'request' in r}
    searches = {(r['id'],r['arm']):r for r in previous if 'query' in r}
    done = {(r['id'],r['arm']) for r in previous if 'verdict' in r}
    for t in TICKETS:
        i = t['id']
        messages = [dict(role='system', content='You maintain a Python service. Follow the requested output format exactly.'),
                    dict(role='user', content='Issue: '+t['issue']+'\nGenerate a single concise code search query to find the faulty definition. Reply only with the query on one line.')]
        q = calls.get((i,'query')) or chat(i, 'query', messages, 40)
        query = q.get('answer','').strip('`').strip()
        for arm in ARMS[i%3:]+ARMS[:i%3]:
            if (i,arm) in done:
                continue
            search = searches.get((i,arm)) or (retrieve(i, arm, query) if query else {})
            costs = [q]
            seen = search.get('paths', [])
            if not query:
                verdict = 'query failure'
            elif 'error' in search:
                verdict = 'search failure'
            else:
                prompt = ('Search results:\n'+search['context']+'\nIssue: '+t['issue']+
                          '\nReplace the faulty return expression. Inputs are nonnegative integers. Use only parameters, integer literals, + - * // % comparisons and or min(a,b) max(a,b). Reply with exactly one line: filename: expression\nExample: unit72.py: x + 1')
                fix = calls.get((i,arm)) or chat(i, arm, messages + [dict(role='assistant', content=q['answer']), dict(role='user', content=prompt)], 80)
                costs.append(fix)
                verdict = 'fix failure' if 'error' in fix else judge(t, fix['answer'], seen)
            tokens = {k:sum(c['usage'][k] for c in costs) for k in ('prompt_tokens','completion_tokens','total_tokens')} if all('usage' in c for c in costs) else None
            record(dict(id=i, arm=arm, verdict=verdict, retrieved=t['target'] in seen, tokens=tokens,
                        ms=round(sum(c['ms'] for c in costs)+search.get('ms',0), 3)))
            print(i, arm, verdict, tokens, flush=True)


def summarize():
    events = [json.loads(line) for line in EVENTS.read_text().splitlines()]
    calls = [e for e in events if 'request' in e]
    print('physical calls', len(calls), 'missing usage', sum('usage' not in e for e in calls),
          'reported tokens', sum(e.get('usage',{}).get('total_tokens',0) for e in calls))
    for arm in ARMS:
        rows = [e for e in events if 'verdict' in e and e['arm']==arm]
        print(arm, 'n', len(rows), 'passed ids', [e['id'] for e in rows if e['verdict']=='pass'],
              'retrieved',sum(e['retrieved'] for e in rows), 'outcomes',dict(collections.Counter(e['verdict'] for e in rows)),
              'charged tokens',sum(e['tokens']['total_tokens'] for e in rows) if all(e['tokens'] for e in rows) else 'incomplete',
              'charged ms',round(sum(e['ms'] for e in rows), 2))


if __name__ == '__main__':
    if '--summary' not in sys.argv:
        run()
    summarize()
