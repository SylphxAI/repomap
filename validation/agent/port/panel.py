"""Passive source reconstruction and literal cross-revision client alignment."""
from collections import Counter, defaultdict
import hashlib, json, os, re, subprocess as sp, sys, tempfile
from pathlib import Path
import mine


def encoded(data): return json.dumps(data,sort_keys=True,separators=(',',':')).encode()
def sha(data): return hashlib.sha256(data).hexdigest()


def sources(store,repo,oid,directory):
    p=mine.git(store,repo,'ls-tree','-z',oid+b':'+directory)
    files={}
    for row in p.stdout.read().rstrip(b'\0').split(b'\0'):
        mode,kind,key=row.split(b'\t',1)[0].split()
        name=row.split(b'\t',1)[1]
        if not name.endswith(b'.go') or name.startswith((b'.',b'_')):continue
        assert mode in (b'100644',b'100755') and kind==b'blob' and re.fullmatch(rb'[A-Za-z0-9_][\w.-]*\.go',name)
        files[name.decode()]=key
    assert p.wait()==0
    return files


def load(store,repo,trees):
    raw={}
    p=sp.Popen(['git','--git-dir',store/repo,'cat-file','--batch'],stdin=sp.PIPE,stdout=sp.PIPE,
               env=dict(PATH=os.environ['PATH'],GIT_CONFIG_NOSYSTEM='1',GIT_CONFIG_GLOBAL='/dev/null',GIT_NO_REPLACE_OBJECTS='1'))
    for key in sorted({k for t in trees for k in t.values()}):
        p.stdin.write(key+b'\n');p.stdin.flush()
        h,t,n=p.stdout.readline().strip().split();assert h==key and t==b'blob'
        data=p.stdout.read(int(n));assert p.stdout.read(1)==b'\n'
        raw[key]=data.decode()
    p.stdin.close();assert p.wait()==0
    return [{f:raw[k] for f,k in t.items()} for t in trees]


def scan(p,**kwargs):
    p.stdin.write(encoded(kwargs)+b'\n');p.stdin.flush()
    return json.loads(p.stdout.readline())


def align(left,right,path,old,new):
    # Static selector calls in a named function, same file / enclosing function
    # (including receiver), preserving counts, order and receiver expressions.
    def decl(ns,name):
        ty,n=name[:2]
        return [s for s in ns if s['Definition'] and s['File']==path and s['Type']==ty and s['Name']==n]
    a,b=decl(left,old),decl(right,new)
    if len(a)!=1 or len(b)!=1 or a[0]['Body']==b[0]['Body']:return 'def'
    oldname=old[1];newname=new[1]
    def bycaller(ns):
        d=defaultdict(list)
        for s in ns:
            if not s['Definition']: d[s['Key']].append(s)
        return d
    before,after=bycaller(left),bycaller(right)
    sites=[];hits={}
    for k in sorted(before):
        if not any(t['Name']==oldname for t in before[k]):continue
        if len(before[k])!=len(after[k]):return 'counts'
        for s,t in zip(before[k],after[k]):
            if s['Base']!=t['Base']:return 'base'
            if s['Name']!=oldname:
                if t['Name']==oldname:return 'inverse'
                continue
            if t['Name']!=s['Name'] or t['Body']!=s['Body']:
                if t['Name']!=newname:return 'name'
                hits[len(sites)]=t['Body']
            sites.append(s)
    if not any(sites[i]['File']!=path for i in hits):return 'nocross'
    if len(sites)>18 or len(hits)>8:return 'size'
    if any(len(s['Body'])>120 for s in sites) or any(len(v)>120 for v in hits.values()):return 'long'
    if any(len(s['Body'])>180 for s in [a[0],b[0]]):return 'signature'
    if any(x['File']==y['File'] and x['Offset']<y['Offset']<x['End'] for x in sites for y in sites):return 'nested'
    if any(mine.BLOCK.search(v.encode()) for v in [oldname,newname,old[0]]):return 'scope'
    return dict(Name=oldname,NewName=newname,Def=a[0],To=b[0]['Body'],Target=a[0]['Caller'],
                Sites=sites,Edits={str(k):v for k,v in hits.items()})


def collect(store,work):
    sp.run(['go','build','-o',work/'scan','scan.go'],check=True,
           env=dict(os.environ,GOENV='off',GOWORK='off',GOPROXY='off',GOTOOLCHAIN='local'))
    p=sp.Popen([work/'scan'],stdin=sp.PIPE,stdout=sp.PIPE)
    panel=[];counts=Counter()
    for repo in mine.PINS:
        for head,files,path,old,new,n in mine.eligible(store,repo):
            directory,name=os.path.split(path)
            ids=head[1],head[0][1:]
            trees=[sources(store,repo,x,directory) for x in ids]
            left,right=load(store,repo,trees)
            reports=[scan(p,Files=fs,Names=[old[1].decode(),new[1].decode()]) for fs in (left,right)]
            if any(r['Invalid'] for r in reports):counts['syntax']+=1;continue
            row=align(*(r['Nodes'] for r in reports),name.decode(),*[tuple(i.decode() for i in d[:2]) for d in (old,new)])
            if isinstance(row,str):counts[row]+=1;continue
            panel.append(dict(row,repo=repo,cluster=sha(repo.encode()+directory),src=sha(encoded(left)),ref=sha(encoded(right)),commit=head[0][1:].decode()))
            dest=work/str(len(panel)-1);dest.mkdir()
            for f,code in left.items():(dest/f).write_text(code)
    p.stdin.close();assert p.wait()==0
    return panel,dict(tasks=len(panel),panel=sha(encoded(panel)),rejections=dict(counts))


if __name__=='__main__':
    with tempfile.TemporaryDirectory() as work:
        tasks,meta=collect(Path(sys.argv[1]),Path(work))
        print(meta,len({(t['repo'],t['commit']) for t in tasks}),sum(len(t['Sites']) for t in tasks),sum(len(t['Edits']) for t in tasks))
        for repo in mine.PINS:
            t=[a for a in tasks if a['repo']==repo]
            print(repo,len(t),sum(len(a['Sites'])>len(a['Edits']) for a in t),sum(len(a['Edits'])>1 for a in t),len({a['cluster'] for a in t}))
