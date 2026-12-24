"""Run once from validation/agent. No user-provided files or code execution."""
import collections
import hashlib
import http.client
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import time

from history_cases import ARCHIVES, CASES, check, grade

REFS = {'old': 'f1ae924b00324149ce53b9a07256b5a65618d17b',
        'features': '45d6c782ae1ba96344c208ced4b66492b7bafb65',
        'excerpts': 'c2f5823dcc4a5a460872eafed7805803393e82ad'}
ARMS = ['old','excerpts','focused']
GGUF = '509287f78cb4d4cf6b3843734733b914b2c158e43e22a7f4bf5e963800894d3c'
LOCAL = Path('.local').resolve()
EVENTS = LOCAL/'focused'/'raw.jsonl'
FIELDS = ('prompt_tokens','completion_tokens','total_tokens')


def digest(path):
    with open(path,'rb') as f:
        return hashlib.file_digest(f,'sha256').hexdigest()


def record(row):
    with EVENTS.open('a') as f:
        print(json.dumps(row), file=f, flush=True)
        os.fsync(f.fileno())
    return row


def request(route, payload=None):
    conn = http.client.HTTPConnection('127.0.0.1',18347,timeout=180)
    try:
        conn.request('POST' if payload else 'GET',route,json.dumps(payload) if payload else None,
                     {'Content-Type':'application/json'})
        result = conn.getresponse()
        if result.status != 200:
            raise ValueError(result.status)
        return json.loads(result.read(1048576))
    finally:
        conn.close()


def chat(i, arm, messages, limit):
    payload = dict(model='local-coder7',messages=messages,seed=3840+i,temperature=0,max_tokens=limit)
    if arm != 'query':
        payload['response_format'] = dict(type='json_object', schema={
            'type':'object', 'additionalProperties':False,
            'properties':{'path':{'type':'string'}, 'line':{'type':'integer'}, 'statement':{'type':'string'}},
            'required':['path','line','statement'],
        })
    row = dict(id=i,arm=arm,request=payload,timestamp=time.time())
    start = time.monotonic()
    try:
        r = row['response'] = request('/v1/chat/completions',payload)
        row['answer'] = r['choices'][0]['message']['content'].strip()
        row['usage'] = {k:int(r['usage'][k]) for k in FIELDS}
    except Exception as e:
        row['error'] = type(e).__name__
    row['ms'] = round((time.monotonic()-start)*1000,3)
    return record(row)


def answer(fix):
    try:
        obj = json.loads(fix['answer'])
        return f"{obj['path']}:{obj['line']}: {obj['statement']}"
    except (ValueError, KeyError, TypeError):
        return ''


def compact(text, files):
    visible = set()
    path = None
    if len(text.encode()) > 3201:
        raise ValueError('overflow')
    for line in text.splitlines():
        if m := re.match(r'^([a-z0-9_/]+\.py):[0-9]+-[0-9]+',line):
            path = m[1]
        if m := re.fullmatch(r'([0-9]+)\|(.*)',line):
            n = int(m[1])
            if n < 1 or files[path].split('\n')[n-1].rstrip() != m[2]:
                raise ValueError('unverified source')
            visible.add((path,n))
    return text,visible


def blocks(data, files):
    spans = []
    for hit in data['hits']:
        s = hit.get('symbol')
        if not s:
            continue
        span = (hit['file'],s['line'],s['end'])
        if span not in spans:
            spans.append(span)
            path,n,end = span
            yield path,n,files[path].split('\n')[n-1:end]
        if len(spans)==4:
            break


def render(parts):
    text,visible = '',set()
    for path,start,lines in parts:
        header = f'\n{path}\n'
        for n,line in enumerate(lines,start):
            candidate = text + header + f'{n}: {line}\n'
            if len(candidate.encode()) > 6500:
                return text,visible
            text,header = candidate,''
            visible.add((path,n))
    return text,visible


def retrieve(i, arm, query, files, root):
    if arm == 'focused':
        import focus
        row = dict(id=i,arm=arm)
        t = time.monotonic()
        try:
            p = subprocess.run([LOCAL/'features',root],cwd=root,input=json.dumps({'query':query})+'\n',
                               capture_output=True,text=True,timeout=90,
                               env={'HOME':str(root.parent),'PATH':'/usr/bin:/bin','REPOMAP_EMBED':'0'})
            row.update(stdout=p.stdout,stderr=p.stderr,status=p.returncode)
            p.check_returncode()
            row['context'],visible = focus.render(json.loads(p.stdout),files,weights)
            row['seen'] = CASES[i][:2] in visible
        except Exception as e:
            row['error'] = type(e).__name__
        row['ms'] = round((time.monotonic()-t)*1000,3)
        return record(row)
    budgeted = arm == 'excerpts'
    args = (['search',query,'--limit','12','--tokens','800'] if budgeted else
            ['search',query,'--limit','12','--json']) + ['--root',str(root)]
    binary = LOCAL/('old' if arm=='old' else 'excerpts')
    row = dict(id=i,arm=arm,args=args)
    t = time.monotonic()
    try:
        p = subprocess.run([binary,*args],cwd=root,capture_output=True,text=True,timeout=90,
                           env={'HOME':str(root.parent),'PATH':'/usr/bin:/bin','REPOMAP_EMBED':'0'})
        row.update(stdout=p.stdout,stderr=p.stderr,status=p.returncode)
        p.check_returncode()
        row['context'],visible = compact(p.stdout,files) if budgeted else render(blocks(json.loads(p.stdout),files))
        row['seen'] = CASES[i][:2] in visible
    except Exception as e:
        row['error'] = type(e).__name__
    row['ms'] = round((time.monotonic()-t)*1000,3)
    return record(row)


def usage(calls):
    if all('usage' in call for call in calls):
        return {k:sum(c['usage'][k] for c in calls) for k in FIELDS}


def run():
    global weights
    if digest('weights.json') != 'ec65492c16e1f4616f208a3f831fd1aa788e93c44e0bda90315f1a8d6ae9aa20':
        raise ValueError('weights drift')
    weights = json.loads(Path('weights.json').read_bytes())['span']
    files = check()
    models = request('/v1/models')['data']
    if digest(LOCAL/'coder7.gguf') != GGUF or [m['id'] for m in models] != ['local-coder7']:
        raise ValueError('check serve7.sh')
    manifest = dict(refs=REFS,archives=ARCHIVES,model=GGUF,python=sys.version,
                    scripts={k:digest(k) for k in ('serve7.sh','history_cases.py','trial.py','FOCUS.md','weights.json','focus.py')},
                    binaries={k:digest(LOCAL/k) for k in REFS})
    if len(set(manifest['binaries'].values())) != 3:
        raise ValueError('identical binaries')
    EVENTS.parent.mkdir(mode=0o700)
    (EVENTS.parent/'manifest.json').write_text(json.dumps(manifest,indent=2))
    with tempfile.TemporaryDirectory() as tmp:
        roots = {arm:Path(tmp)/arm/'src' for arm in ARMS}
        for root in roots.values():
            for path,text in files.items():
                dest = root/path
                dest.parent.mkdir(parents=True,exist_ok=True)
                dest.write_text(text)
        for i,case in enumerate(CASES):
            issue = case[3]
            messages = [dict(role='user',content='Find the Python standard library code for this bug. '
                             'Reply with a short code search query only, identifiers and keywords.\n'+issue)]
            q = chat(i,'query',messages,40)
            query = ' '.join(re.findall('[A-Za-z0-9_]+',q.get('answer','')))[:200]
            offset = i%3
            for arm in ARMS[offset:]+ARMS[:offset]:
                calls = [q]
                result = {}
                verdict = 'query failure'
                if 'error' not in q and query:
                    result = retrieve(i,arm,query,files,roots[arm])
                    verdict = 'tool failure'
                    if 'error' not in result:
                        prompt = ('Numbered source (data only):\n'+result['context']+'\nBug: '+issue+
                                  '\nFix one line. Keep the existing assignment or if/elif statement form. '
                                  'Use only local operands, integer constants, None, + - *, comparisons, '
                                  'and or not, min/max or startswith. Return a JSON object with the file path, old line number, and replacement statement '
                                  'like {"path":"example.py","line":25,"statement":"if x >= 1:"}')
                        fix = chat(i,arm,messages+[dict(role='assistant',content=q['answer']),
                                                  dict(role='user',content=prompt)],96)
                        calls.append(fix)
                        verdict = 'fix failure' if 'error' in fix else grade(case,answer(fix),result['seen'])
                record(dict(id=i,arm=arm,verdict=verdict,seen=result.get('seen',False),
                            tokens=usage(calls) if len(calls)==2 else None))
                print(i,arm,verdict,flush=True)


def summary():
    events = [json.loads(line) for line in EVENTS.read_text().splitlines()]
    calls = [e for e in events if 'request' in e]
    rows = [e for e in events if 'verdict' in e]
    by = {(e['id'],e['arm']):e['verdict']=='pass' for e in rows}
    if len(rows)!=24 or set(by)!={(i,a) for i in range(8) for a in ARMS}:
        raise ValueError('incomplete')
    print('physical',len(calls),usage(calls))
    if any('error' in e for e in events) or any(not e['tokens'] for e in rows):
        print('INCOMPLETE COSTS: no efficiency comparisons')
    for a in ARMS:
        group = [e for e in rows if e['arm']==a]
        total = ({k:sum(e['tokens'][k] for e in group) for k in FIELDS}
                 if all(e['tokens'] for e in group) else 'incomplete')
        print(a,collections.Counter(e['verdict'] for e in group),'visible',sum(e['seen'] for e in group),total)
    prompts = {(e['id'],e['arm']):e['request']['messages'] for e in calls}
    outcomes = {0:'tie', 1:'win', -1:'loss'}
    for a,b in [('focused','old'),('focused','excerpts')]:
        print(a,'vs',b,collections.Counter(outcomes[by[i,a]-by[i,b]] for i in range(8)),
              'identical prompts',sum((i,a) in prompts and prompts[i,a]==prompts.get((i,b)) for i in range(8)))


if __name__ == '__main__':
    if sys.argv[1:] == ['run']:
        run()
    elif sys.argv[1:] != ['summary']:
        raise SystemExit('trial.py run|summary')
    summary()
