"""Local query expansion with hypothetical diffs. No generated text sink."""
from collections import Counter
from math import log
import re

import torch

from dense import inputs
from surprise import Surprise

DEMO = '''# Issue: Hiding a window leaves an active timer
# Context: src/window.cc
void Window::hide() { visible = false; }
diff --git a/src/window.cc b/src/window.cc
@@
 void Window::hide() {
+   clock.cancel();
    visible = false;
# Issue: Reject unknown operators at parse time
# Context: parser/expr.py
from .token import parse_op
diff --git a/parser/token.py b/parser/token.py
@@
 def parse_op(raw):
+    if raw not in ops: raise ParseError(raw)
'''


def words(text):
    return {w.lower() for t in re.findall('[a-zA-Z][a-zA-Z0-9_]{2,}',text)
            for w in [t,*re.split('_|(?<=[a-z0-9])(?=[A-Z])',t)] if len(w)>=3}


def novel(hypotheses,prompt,query):
    supplied=words(prompt)|words(query)
    return Counter(t for h in hypotheses for t in words(h)-supplied)


class Draft(Surprise):
    @torch.inference_mode()
    def expand(self,texts):
        def encode(t):return self.tok.encode(t).ids
        prefix=[50256]+encode(DEMO+'# Issue: ')+encode(' '.join(texts[0].split()))[:144]
        for passage in texts[1:3]:
            prefix+=encode('\n# Context: ')+encode(passage)[:56]
        prefix+=encode('\ndiff --git a/')
        g=torch.Generator().manual_seed(3840)
        n=8
        first=self.model.transformer(input_ids=torch.tensor([prefix]),use_cache=True)
        self.tokens+=len(prefix)
        cache=first.past_key_values
        cache.batch_repeat_interleave(n)
        h=first.last_hidden_state[:,-1].expand(n,-1)
        tokens=[]
        for step in range(40):
            if step:
                h=self.model.transformer(input_ids=tokens[-1],past_key_values=cache,use_cache=True).last_hidden_state[:,-1]
                self.tokens+=n
            logits=self.model.lm_head(h)[:,:50257]
            value,index=logits.topk(40)
            sampled=torch.multinomial((value/.8).softmax(-1),1,generator=g)
            tokens.append(index.gather(1,sampled))
        drafts=self.tok.decode_batch(torch.cat(tokens,1).tolist())
        return novel(drafts,self.tok.decode(prefix),texts[0])


def orders(query,paths,files,predicted):
    names=[words(p) for p in paths]
    bags=[words(files[p][:131072].decode(errors='replace')) | name for p,name in zip(paths,names)]
    actual=words(query)
    wanted=actual|predicted.keys()
    df=Counter(t for bag in bags for t in bag & wanted)
    idf2={t:log((len(paths)+1)/(count+.5))**2 for t,count in df.items()}
    def evidence(v):
        s=[sum(idf2[t]*v[t]*(1+2*(t in name)) for t in sorted(bag & v.keys())) for name,bag in zip(names,bags)]
        peak=max(s,default=0) or 1
        return [x/peak for x in s]
    literal=evidence(dict.fromkeys(actual,1))
    inferred=evidence(predicted)
    def rank(added):
        score=[a+b*added+6/(i+6) for i,(a,b) in enumerate(zip(literal,inferred))]
        return paths[:5]+[paths[i] for i in sorted(range(5,len(paths)),key=lambda j:-score[j])]
    return {'native':paths,'literal':rank(False),'draft':rank(True)}


def predict(model,query,hits,files):
    texts,_=inputs(query,hits,files)
    paths=list(dict.fromkeys(h['path'] for h in hits))
    query=texts[0]
    return orders(query,paths,files,model.expand(texts))


def compare(c,gold,rankings):
    if not gold:raise ValueError('empty')
    c['queries']+=1
    c['multi']+=len(gold)>1
    top=rankings['native'][:10]
    base=gold.issubset(top)
    for key,order in rankings.items():
        if set(order)!=set(rankings['native']) or len(set(order))!=len(order) or order[:5]!=top[:5]:
            raise ValueError('pool')
        selected=order[:10]
        hit=gold.issubset(selected)
        extra=[p for p in order if p not in top][:5]
        c[key+'_extra']+=not base and len(gold)<=10 and gold.issubset(top+extra)
        c[key+'_all10']+=hit
        c[key+'_multi10']+=hit and len(gold)>1
        c[key+'_won']+=hit and not base
        c[key+'_lost']+=base and not hit
        c[key+'_changed']+=set(selected)!=set(top)
