"""One visible-line action, scored offline. No source or response in standard output."""
from collections import Counter
from hashlib import sha256
import http.client
import json
from math import log
import os
from pathlib import Path
import random
import re
import subprocess as sp
import sys
import tempfile

from scan import SAFE

ARMS = ['lexical', 'context', 'compact', 'focus']
PANEL = 'c5c36290a313d80f66aa0c474402821e4820bc571ca9300a5e37e183125447c4'
MODEL = '509287f78cb4d4cf6b3843734733b914b2c158e43e22a7f4bf5e963800894d3c'
STOP = set('''an is and or are on in to not of with from the for does have has by as be do if you did mean only
    type types property properties missing exist object literal may specify known argument parameter assignable
    string number bigint boolean true false interface class function const var let import new require return this
    void any never undefined null async await module declare export readonly static default error overload call
    matches following last gave expected but got unknown'''.split())


def encode(x):
    return json.dumps(x, sort_keys=True, separators=(',', ':')).encode()


def digest(x):
    return sha256(x).hexdigest()


def js(name, rows):
    data = b''.join(encode(r)+b'\n' for r in rows)
    out = sp.check_output(['node', name+'.cjs'], input=data)
    return list(map(json.loads, out.splitlines()))


def load(d):
    checks = {}
    for i in range(8):
        for r in map(json.loads, (d/f'strict.{i}').open()):
            if r['id'] in checks:
                raise ValueError('duplicate control')
            checks[r['id']] = r['result']
    tasks = []
    for c in map(json.loads, (d/'cases').open()):
        if isinstance(checks[c['id']], list) and c['delta'][0]==1 and c['delta'][1]<=1:
            tasks.append(c)
    if len(checks)!=426 or len(tasks)!=48 or len(set(c['pkg'] for c in tasks))!=35 or digest(
            '\n'.join(c['id'] for c in tasks).encode()) != PANEL:
        raise ValueError('panel drift')
    reqs = js('request', [dict(example=c['example'], errors=checks[c['id']]) for c in tasks])
    return list(zip(tasks, reqs, strict=True))


def words(text):
    return re.findall(r'[a-zA-Z_$][a-zA-Z_$0-9]*', text)


def terms(request):
    weighted = {}
    for field, score in [('diagnostic', 2), ('code', 1)]:
        for w in words(request[field]):
            if w not in STOP and len(w)>1:
                weighted.setdefault(w, score)
    return dict(list(weighted.items())[:24]) or {'index': 1}


def source(before):
    files = {f:s for f,s in before.items() if f.endswith('.d.ts')}
    if 'index.d.ts' not in files or any(not SAFE.fullmatch(k) or {'.', '..'} & set(k.split('/')) for k in files):
        raise ValueError('paths')
    return files


def lines(files):
    return {(f,n):s for f in sorted(files)
            for n,s in enumerate(re.split('[\r]\n|[\r\n\u2028\u2029]', files[f]), 1)}


def rank(src, weights):
    present = {key: weights.keys() & set(words(text)) for key,text in src.items()}
    df = Counter(w for terms in present.values() for w in terms)
    scale = {w:weights[w]*log(1+len(src)/n) for w,n in df.items()}
    def score(key):
        text = src[key].strip()
        code = not text.startswith(('/', '*'))
        return sum(scale[w] for w in sorted(present[key])) * (1 if code else 0.1)
    return sorted((k for k in src if present[k]), key=lambda k:-score(k))


def retrieve(files, query, exe, arm):
    with tempfile.TemporaryDirectory() as d:
        root = Path(d)/'src'
        for f, text in files.items():
            p = root/f
            p.parent.mkdir(parents=True, exist_ok=True)
            p.write_bytes(text.encode())
        args = ['context','--query',query,'--tokens','800'] if arm=='context' else ['search',query,'--limit','24']
        raw = sp.check_output([exe,*args,'--json'], cwd=root, env={'HOME':d, 'PATH':'/usr/bin:/bin',
                              'REPOMAP_EMBED':'0'}, timeout=90, stderr=sp.PIPE)
        result = json.loads(raw)
        if arm=='context':
            return [(a['path'],a['start'],a['end']) for unit in result['targets'] for a in [unit['anchor']]]
        return [(h['file'],h['start'],h['end']) for h in result['hits']]


def project(src, lexical, arm, spans):
    small = arm in ('focus','compact')
    size, budget = (11, 900) if small else (40, 3200)
    order = []
    if arm=='context':
        for f,a,b in spans:
            order.extend((f,i) for i in range(a,b+1))
        for f,i in lexical:
            order.extend((f,i+j) for j in [0,1,-1,2,-2])
    else:
        anchors = lexical.copy()
        if arm=='focus':
            # Keep symbol headings and the most specific matches within each hit.
            anchors = []
            for f,a,b in spans:
                local = [(p,i) for p,i in lexical if f==p and a<=i<=b]
                anchors.extend([(f,a)]+local[:3])
            anchors.extend(lexical)
        for f,i in dict.fromkeys(anchors):
            order.extend((f,i+j) for j in ([0,1,-1] if small else [0,1,-1,2,-2]))
    # Keep a nonempty menu even if there are no hits.
    out = []
    order = list(dict.fromkeys(order))
    for j,k in enumerate(order+list(src)):
        if j>=len(order) and out:
            break
        text = src.get(k,'').strip()
        if not text or text.startswith(('//','/*','*')) or len(text.encode())>min(budget,400):
            continue
        budget -= len(text.encode())
        out.append(k)
        if len(out)==size:
            break
    return sorted(out)


def message(request, src, ids):
    parts = ['Fix the TypeScript declarations to support this usage without breaking the existing API.',
             request['code'], 'Compiler: '+request['diagnostic'],
             'Old .d.ts source excerpts (editable row IDs, ... means skipped lines):']
    last, line = None, 0
    for n,(f,i) in enumerate(ids, 1):
        if f!=last:
            parts.append(f)
        elif i!=line+1:
            parts.append('...')
        parts.append(f'{n}: {src[f,i].rstrip()}')
        last, line = f, i
    parts += ['Make one minimal edit. Output: ID action code',
              'ID is a listed row number. Use replace to rewrite that row, before or after to insert a new row next to it.',
              'Write a complete single line, matching existing syntax and types. No markdown or comments.',
              'For example, to add an optional retries property directly below row 3 inside interface Settings, answer: 3 after retries?: number;',
              'To widen the existing size type at row 5 to also accept null, answer: 5 replace size: number | null;',
              'Your one-line edit to fix the compiler error above:']
    return '\n'.join(parts).replace('<|','< |')


def payload(i, request, src, ids):
    nums = ' | '.join(f'"{j}"' for j in range(1,len(ids)+1))
    grammar = 'root ::= ('+nums+') " " ("replace" | "before" | "after") " " [^\\r\\n]+\n'
    return dict(model='local-coder7', messages=[dict(role='user', content=message(request,src,ids))],
                max_tokens=105, temperature=0, grammar=grammar, seed=3840+i)


def chat(req):
    conn = http.client.HTTPConnection('127.0.0.1',18347,timeout=240)
    try:
        conn.request('POST','/v1/chat/completions',encode(req),{'Content-Type':'application/json'})
        r = conn.getresponse()
        if r.status!=200:
            raise ValueError(r.status)
        out = json.loads(r.read())
        u = out['usage']
        if u['prompt_tokens']+u['completion_tokens']!=u['total_tokens']:
            raise ValueError('usage')
        return out
    finally:
        conn.close()


def decode(ids, response):
    choice = response['choices'][0]
    content = choice['message']['content']
    match = re.fullmatch(r'([1-9]\d?) (replace|before|after) ([^\r\n]+)', content)
    if match and choice['finish_reason']=='stop' and int(match[1])<=len(ids):
        file, line = ids[int(match[1])-1]
        return dict(file=file,line=line,action=match[2],text=match[3])
    return {}


def observe(i, files, request, arm, old, new):
    src = lines(files)
    weights = terms(request)
    lexical = rank(src, weights)
    spans = []
    error = None
    if arm in ('context','focus'):
        try:
            spans = retrieve(files, ' '.join(weights), old if arm=='context' else new, arm)
        except (sp.SubprocessError,ValueError,KeyError) as err:
            error = type(err).__name__
    ids = project(src, lexical, arm, spans)
    # At most 3.5k input bytes, including whitespace and instructions. Even byte tokens fit.
    while ids and len(message(request,src,ids).encode())>3500:
        ids.pop()
    return dict(i=i, arm=arm, spans=spans, error=error, ids=ids,
                request=payload(i, request, src, ids) if ids else None)


def schedule(panel):
    for i,(c,t) in enumerate(panel):
        arms = ARMS.copy()
        random.Random(i+3840).shuffle(arms)
        for arm in arms:
            yield i, c, t, arm


def main(d, old, new):
    d = Path(d)
    panel = load(d)
    if digest(Path('../.local/coder7.gguf').read_bytes())!=MODEL:
        raise ValueError('model')
    meta = dict(model=MODEL, panel=PANEL, old=digest(Path(old).read_bytes()), new=digest(Path(new).read_bytes()))
    with (d/'meta').open('xb') as f:
        f.write(encode(meta))
    with (d/'raw').open('xb') as f:
        for i,c,t,arm in schedule(panel):
            e = observe(i,source(c['before']),t,arm,old,new)
            e['response'] = chat(e['request']) if e['request'] else None
            f.write(encode(e)+b'\n')
            f.flush()
            os.fsync(f.fileno())
            print(i, arm, flush=True)


if __name__=='__main__':
    main(*sys.argv[1:])
