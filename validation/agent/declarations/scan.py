"""Mine prospective compatibility repairs. Git blobs are only read as data."""
import collections
import json
import re
import subprocess as sp
import sys

PIN = '21f1da147ae863aae0cf6b687cdacd77182d0ac5'
BOTTOM = 'e67fdb2c46703af9cd737e7c461c768d654c22d7'
SAFE = re.compile(r'[a-zA-Z0-9._-]+(?:/[a-zA-Z0-9._-]+)*')


def git(*args):
    return sp.check_output(['git', '--git-dir=' + sys.argv[1], *args])


def blobs(base, prefix):
    rows = {}
    size = 0
    for entry in git('ls-tree', '-r', '-z', base + ':' + prefix).split(b'\0'):
        if not entry:
            continue
        meta, name = entry.split(b'\t', 1)
        path = name.decode('utf-8')
        if not path.endswith('.ts'):
            continue
        if not meta.startswith(b'100') or not SAFE.fullmatch(path) or set(path.split('/')) & {'.','..'}:
            return {}
        data = git('cat-file','blob', meta.split(b' ')[2].decode())
        size += len(data)
        if size > 1_500_000 or len(rows) >= 180 or b'\0' in data:
            return {}
        rows[path] = data.decode('utf-8')
    return rows


def frames(counts):
    raw = git('log','--first-parent','--format=%x00%H %P %ct','--no-renames','--numstat', BOTTOM + '..' + PIN)
    frames = raw.split(b'\0')[1:]
    assert len(frames) == 3718
    for frame in reversed(frames):
        counts['seen'] += 1
        lines = frame.decode('utf-8', 'replace').splitlines()
        head, base, epoch = lines[0].split()
        rows = [row.split('\t') for row in lines[1:] if row]
        if not rows or any(len(row)!=3 or not SAFE.fullmatch(row[2]) or row[0]=='-' for row in rows):
            continue
        groups = {tuple(p.split('/')[:2]) for _,_,p in rows}
        if len(groups) != 1:
            continue
        prefix = next(iter(groups))
        if len(prefix)!=2 or prefix[0]!='types' or not re.fullmatch('[a-z0-9_.-]+', prefix[1]):
            continue
        prefix = '/'.join(prefix)
        changes = {p[len(prefix)+1:]:(int(a),int(d)) for a,d,p in rows if p.endswith('.ts')}
        decls = [f for f in changes if f.endswith('.d.ts')]
        if len(decls)!=1 or len(changes)!=2:
            continue
        decl, = decls
        test, = changes.keys()-set(decls)
        a,d = changes[decl]
        ta,td = changes[test]
        if not (0 < a+d and a<=6 and d<=4 and ta>0 and ta+td<=60):
            continue
        counts['small'] += 1
        if not git('ls-tree', base, '--', prefix):
            continue
        try:
            before = blobs(base,prefix)
            if decl not in before or 'index.d.ts' not in before:
                continue
            after = blobs(head,prefix)
        except UnicodeDecodeError:
            continue
        if not {decl,test}<=after.keys() or any(v not in before for v in after if v!=test):
            continue
        counts['blobs'] += 1
        yield dict(id=head, base=base, pkg=prefix[6:], decl=decl, test=test,
                   delta=[a,d,ta,td], before=before, new=after[decl], example=after[test])


if __name__ == '__main__':
    counts=collections.Counter()
    for case in frames(counts):
        print(json.dumps(case, sort_keys=True))
    print(dict(counts),file=sys.stderr)
