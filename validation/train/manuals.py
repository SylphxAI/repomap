"""Offline prose -> example/API -> source bridge at a single parent."""
from collections import Counter, defaultdict
from math import log1p, sqrt
import os
import re
import subprocess


TREE = 32 << 20
TOTAL = 6 << 20
PAGE = 256 << 10
COUNT = 2048
OID = re.compile(rb'(?:[0-9a-f]{40}|[0-9a-f]{64})')
SKIP = re.compile(
    rb'(?:^|[/._ -])(?:vendor(?:ed|s)?|third[-_ ]?party|external|deps|node_modules|'
    rb'build|dist|out|html|site|generated|gen|static|assets|public|target|coverage|'
    rb'tests?|fixtures?|testdata|snapshots?|archives?|translations?|locales?|'
    rb'change[-_ ]?logs?|changes?|history|news|releases?(?:[-_ ]?notes?)?|'
    rb'whatsnew|what[-_ ]?s[-_ ]?new|upgrading|licenses?|authors?|conduct|'
    rb'contributing|security|copyright|notice)(?:$|[/._ -])')


def _git(work, args, data=None):
    # No inherited repo overrides, transports, lazy fetch or replace objects.
    env = dict(PATH=os.environ['PATH'], GIT_CONFIG_NOSYSTEM='1', GIT_CONFIG_GLOBAL=os.devnull,
               GIT_ALLOW_PROTOCOL='', GIT_NO_LAZY_FETCH='1', GIT_OPTIONAL_LOCKS='0')
    cmd = ['git', '--no-replace-objects', *args]
    with subprocess.Popen(cmd, cwd=work, env=env, stdin=subprocess.PIPE,
                          stdout=subprocess.PIPE, stderr=subprocess.DEVNULL) as proc:
        if data is not None:
            raw, _ = proc.communicate(data)
        else:
            proc.stdin.close()
            raw = proc.stdout.read(TREE + 1)
            if len(raw) > TREE:
                proc.kill()
                return b''
        if proc.wait():
            raise ValueError('manual object read failed')
        return raw


def _pages(work, base):
    if not isinstance(base, str) or not OID.fullmatch(base.encode()):
        raise ValueError('expected full parent OID')
    chosen = {}
    left = TOTAL
    tree = _git(work, ['ls-tree', '-r', '-l', '-z', base, '--'])
    for row in tree.split(b'\0'):
        if not row:
            continue
        header, path = row.split(b'\t', 1)
        path = path.lower()
        if not path.endswith((b'.md', b'.markdown', b'.rst', b'.adoc', b'.asciidoc')):
            continue
        mode, kind, oid, size = header.split()
        if mode not in (b'100644', b'100755') or kind != b'blob' or oid in chosen:
            continue
        if (len(path) > 1024 or path.startswith(b'.') or b'/.' in path or b'\\' in path
                or SKIP.search(path) or not OID.fullmatch(oid)):
            continue
        n = int(size)
        if 0 < n <= min(PAGE, left):
            chosen[oid] = (n, path)
            left -= n
            if not left or len(chosen) == COUNT:
                break
    if not chosen:
        return
    raw = _git(work, ['cat-file', '--batch', '-z'], b''.join(k+b'\0' for k in chosen))
    pos = 0
    for oid, (n, path) in chosen.items():
        header = oid + b' blob %d\n' % n
        if not raw.startswith(header, pos):
            raise ValueError('unexpected manual blob header')
        pos += len(header)
        page = raw[pos:pos+n]
        pos += n + 1
        if raw[pos-1:pos] != b'\n':
            raise ValueError('truncated manual blob')
        if re.search(rb'[\x00-\x08\x0b\x0e-\x1f\x7f]', page):
            continue
        try:
            page.decode('utf8')
        except UnicodeDecodeError:
            continue
        yield page, path.endswith((b'.adoc', b'.asciidoc'))


WORD = re.compile(rb'\b[a-zA-Z_]\w{2,63}\b')
CALL = re.compile(rb'\b([a-zA-Z_]\w{2,63})[ \t]*\(')
INLINE = re.compile(rb'`{1,2}([^`\r\n]{1,160})`{1,2}')
DIRECTIVE = re.compile(rb'\.\. [\w:]+::[ \t]+([\w.]+)')
DECL = re.compile(rb'\b(?:fn|def|func|type|function|class|enum|trait|struct|interface|const|module|var|let|defp)\s+(?:\([^()\n]{1,60}\)\s+)?([a-zA-Z_]\w{2,63})\b')
STOP = set(b'''the and are for with that this those these from how you your when where why not
can will would could should have has was were does did had use using used get set all any new
but then than there their into out its our also only which what about some want like just more
after before now one two see may must such example examples code block source true false none
null return import class def function const var let try error file issue bug expected actual
work working works fails failed version'''.split())


def _windows(page, asciidoc):
    # Group whole lines so an example can borrow context across paragraph breaks.
    fence = None
    text, refs = [], []
    length = 0
    prev = (b'', ())
    for line in page.splitlines():
        if len(line) > 2048:
            continue
        clean = line.strip()
        if fence and clean.startswith(fence):
            fence = None
            continue
        if not fence and (clean.startswith((b'```', b'~~~')) or (asciidoc and clean == b'----')):
            fence = clean[:3] if clean != b'----' else clean
            continue
        if fence or line.startswith((b'    ', b'\t')):
            refs.extend(WORD.findall(line))
        else:
            refs.extend(CALL.findall(line))
            for span in INLINE.findall(line) + DIRECTIVE.findall(line):
                refs.extend(WORD.findall(span))
            text.append(INLINE.sub(b' ', line))
        length += len(line) + 1
        if length >= 480:
            block = b' '.join(text), tuple(refs)
            yield prev[0]+b' '+block[0], prev[1]+block[1]
            prev = block
            text, refs, length = [], [], 0
    if length:
        yield prev[0]+b' '+b' '.join(text), prev[1]+tuple(refs)


def _links(files, wanted):
    links = defaultdict(list)
    left = 50_000_000
    for path in sorted(files)[:10000]:
        if not left:
            break
        data = files[path][:min(left, PAGE)]
        left -= len(data)
        if b'\0' in data:
            continue
        data = data.lower()
        hits = wanted.intersection(WORD.findall(data))
        if not hits:
            continue
        stem = path.split('/')[-1].split('.')[0].lower().encode()
        strong = set(DECL.findall(data)) | {stem}
        for name in hits:
            if len(links[name]) <= 64:
                links[name].append((path, 4 if name in strong else 1))
    return {k: v for k, v in links.items() if len(v) <= 64}


def build(work, base, files):
    """Use caller-supplied source bytes from base; read only manual blobs from Git."""
    passages, df, wanted = [], Counter(), set()
    for page, asciidoc in _pages(work, base):
        for text, refs in _windows(page, asciidoc):
            names = set(r.lower() for r in refs) - STOP
            if not names or len(names) > 64:
                continue
            terms = set(WORD.findall(text.lower())) - STOP - names
            if terms:
                passages.append((terms, names))
                df.update(terms)
                wanted.update(names)
    return passages, df, _links(files, wanted) if wanted else {}


def predict(idx, q):
    """Return all positive paths, strongest first; no fallback to direct query matches."""
    passages, df, links = idx
    query = q[:24000].lower().encode()[:24000]
    title = set(WORD.findall(query.split(b'\n', 1)[0][:400]))
    weights = {t: (2 if t in title else 1)*log1p(len(passages)/df[t])
               for t in WORD.findall(query) if df[t]}
    best = {}
    for terms, names in passages:
        shared = terms.intersection(weights)
        if shared:
            mass = sum(weights[t] for t in sorted(shared))
            score = mass*mass / sqrt((12+len(terms))*len(names))
            for name in names:
                best[name] = max(score, best.get(name, 0))
    scores = Counter()
    for name in sorted(best):
        if name in links:
            for path, strength in links[name]:
                scores[path] += best[name]*strength / len(links[name])
    return sorted(scores, key=lambda p: (-scores[p], p))
