"""Disjoint task draw and positive/negative controls before any tools or inference."""
from collections import Counter
from pathlib import Path
import re
import sys

sys.path.insert(0,str(Path(__file__).resolve().parents[1]/'binding'))
import frame as f
import experiment as tools

RUN = f.ART/'keywords'
tools.RUN = RUN


def draw(files,defs,calls):
    previous=f.sample(files,defs,calls)
    if f.digest(f.encode(list(map(f.describe,previous))))!=tools.SAMPLE: raise ValueError('prior')
    used={(t['file'],t['name']) for t in previous}
    counts=Counter((p,d.name) for p,d in defs)
    def key(t):return f.digest(f.encode(['keywords']+f.fields(t)))
    eligible=sorted(f.frame(defs,calls),key=key)
    panel=[]
    for simple in (False,True):
        for t in eligible:
            p,name,keep=f.fields(t)
            if (p,name) in used or counts[p,name]!=1:continue
            g=len(t['gold']);m=len(t['sites'])
            if g>10 or not (m==g and m<=24 if simple else 2*g<=m<=60):continue
            d=t['definition'];pos=d.args.posonlyargs+d.args.args
            if not all(re.fullmatch('[a-zA-Z_]\\w*',a.arg,flags=re.ASCII) for a in pos):continue
            a=pos[keep]
            new=f.insert(files[p],a.lineno,a.col_offset)
            try:compile(new,'','exec')
            except SyntaxError:continue
            stratum='simple' if simple else 'multi' if len({s for s,c in t['gold']})>1 else 'single'
            panel.append(dict(t,stratum=stratum,edited=new))
            used.add((p,name))
    return sorted(panel,key=key)


def controls():
    files,defs,calls=f.library()
    panel=draw(files,defs,calls)
    for t in panel:
        sites=[(p,c) for p,c,_ in t['sites']]
        names=f.describe(t)['names']
        good={i:names[t['keep']:len(c.args)] for i,(p,c) in enumerate(sites) if (p,c) in t['gold']}
        if tools.judge(t,sites,files,good)!='pass' or tools.judge(t,sites,files,{})=='pass':raise ValueError('controls')
        if len(set(tuple(f.site(*s)) for s in sites))!=len(sites):raise ValueError('sites')
    return files,panel,f.digest(f.encode(list(map(f.describe,panel))))


if __name__=='__main__':
    files,panel,h=controls()
    print(len(panel),h)
    print(Counter(t['keep'] for t in panel))
    for k in ('multi','single','simple'):
        sub=[t for t in panel if t['stratum']==k]
        print(k,len(sub),len(set(t['file'] for t in sub)),sum(len(t['gold']) for t in sub),sum(len(t['sites']) for t in sub))
