# candidate Git pairs for further AST checks
import re,sys,subprocess as sp, json,pathlib
p=sys.argv[1]; d='mine/'+p.split('/')[1]; out=open('pairs/'+p.split('/')[1],'w'); n=0
proc=sp.Popen(['git','-C',d,'log','--no-merges','--no-renames','--no-ext-diff','-p','-U0','--full-index','--format=!%H %P','--','*.py'],stdout=sp.PIPE)
def flush():
 global n
 if len(cs)!=2 or not a or len(a)>60:return
 for f,(b,h,names) in a.items():
  if names:
   print(json.dumps([cs,f,sorted(names),{k:v[:2] for k,v in a.items()}]),file=out); n+=1
cs=[];a={};f=None
for l in proc.stdout:
 if l.startswith(b'!'):
  flush();cs=l[1:].decode().split(); a={};f=None
 elif l.startswith(b'diff --git'):
  f=None; m=re.fullmatch(rb'diff --git a/([a-zA-Z0-9_./-]+\.py) b/\1\n',l)
  if m: f=m[1].decode()
 elif f and l.startswith(b'index '):
  x,y=l.split()[1].decode().split('..');
  if x=='0'*40 or y=='0'*40: f=None
  else:a[f]=[x,y,set()]
 elif f and f in a and l[:1] in (b'+',b'-',b'@'):
  m=re.match(rb'(?:[+-]|@@ .*? @@ )(?:async )?def (\w+)\(',l)
  if m:a[f][2].add(m[1].decode())
flush();print(p,n,proc.wait())
