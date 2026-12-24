"""Run from this directory, with ../serve7.sh active. Synthetic only."""
from experiment import ARMS, chat, decode, js, observe, source
import sys

c = dict(pkg='pkg', decl='index.d.ts', test='test.ts', before={
    'index.d.ts':'export interface Options {\n flag: boolean;\n}\nexport function read(opt: Options): string;\n',
    'test.ts':'import {read} from "pkg"; read({flag:true});'},
    example='import {read} from "pkg"; read({flag:false, name:"John"});')
c['new'] = c['before']['index.d.ts'].replace(' flag:', ' name?: string;\n flag:')
t = dict(code=c['example'], diagnostic="Object literal may only specify known properties, and 'name' does not exist in type 'Options'.")
for arm in ARMS:
    e = observe(0,source(c['before']),t,arm,*sys.argv[1:])
    assert e['error'] is None and (arm not in ('focus','context') or e['spans'])
    assert 3<=len(e["ids"])<=4 and all(k=='index.d.ts' for k,_ in e['ids'])
    out = chat(e['request'])
    edit = decode(e['ids'],out)
    print(arm, out['usage']['total_tokens'],edit, js('judge',[dict(c=c,**edit)]))
    assert edit
