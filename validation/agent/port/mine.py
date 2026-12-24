"""Passive search for multi-file Go method migrations in open training histories."""
from pathlib import Path
import subprocess, os, re, sys

PINS={'cli_cli':'b3be16e98e1413f5bb0943c06402516cec3fd3b4',
      'gohugoio_hugo':'10da2bd765d227761641f94d713d094e88b920ae',
      'junegunn_fzf':'e15cba0c8c7c9dd3388d260cf5b5de7fc044dfbc'}
BLOCK=re.compile(rb'(?i)\b(?:vuln\w*|security|password|cve|credential\w*|secret\w*|auth\w*|crypto\w*|token\w*|xss|injection|exploit\w*|malicious|leak\w*)\b')
DEF=re.compile(rb'^func \((?:\w+\s+)?\*?(\w+)\)\s+(\w+)\s*\(([^()]*)\)')


def git(store,repo,*args):
    return subprocess.Popen(['git','--git-dir',str(store/repo),*args],stdout=subprocess.PIPE,
                            env=dict(PATH=os.environ['PATH'],GIT_CONFIG_NOSYSTEM='1',GIT_CONFIG_GLOBAL='/dev/null',
                                     GIT_NO_REPLACE_OBJECTS='1'))


def edits(store,repo):
    p=git(store,repo,'log','--first-parent','--no-merges','--format=:%H %P %s','-p','--no-ext-diff',
          '--no-textconv','--no-renames','--diff-filter=M','-U0',PINS[repo],'--','*.go')
    head=None
    for line in p.stdout:
        if line.startswith(b':'):
            if head: yield head,files
            head=line.rstrip().split(b' ',3)
            if len(head)<3 or BLOCK.search(head[2]+(b' '+head[3] if len(head)>3 else b'')):
                head=None
            files={}; path=None
        elif head:
            if line.startswith(b'diff --git '): path=None
            elif line.startswith(b'+++ b/') and path is None:
                path=line[6:].rstrip()
                if not re.fullmatch(rb'[\w./-]+\.go',path) or b'vendor/' in path or BLOCK.search(path):
                    head=None
                else: files[path]=([],[])
            elif path and line[0:1] in (b'-',b'+'):
                files[path][line.startswith(b'+')].append(line[1:].strip())
    if head: yield head,files
    assert p.wait()==0


def declarations(files):
    for path,sides in files.items():
        if path.endswith(b'_test.go'):continue
        old,new=[[m.groups() for row in rows if (m:=DEF.match(row))] for rows in sides]
        if len(old)==len(new)==1 and old[0][0]==new[0][0] and old[0]!=new[0]:
            yield path,old[0],new[0]


def eligible(store,repo):
    for head,files in edits(store,repo):
        if len(files)<2:continue
        for path,old,new in declarations(files):
            def uses(call,rows):return sum(row.count(b'.'+call[1]+b'(') for row in rows)
            other=[(uses(old,sides[0]),uses(new,sides[1])) for f,sides in files.items()
                   if f!=path and os.path.dirname(f)==os.path.dirname(path)]
            count=sum(min(a,b) for a,b in other)
            if count: yield head,files,path,old,new,count


if __name__=='__main__':
    for repo in PINS:
        sample=list(eligible(Path(sys.argv[1]),repo))
        print(repo,len(sample),'renames',sum(a[1]!=b[1] for _,_,_,a,b,_ in sample),
              'pairs',sum(c for *_,c in sample),'multi',sum(c>1 for *_,c in sample))
