"""Development only. Query-conditioned walks through unlabeled source blocks."""
from collections import Counter, defaultdict
from functools import lru_cache
import json
from pathlib import Path
import sys
import traceback
from tempfile import TemporaryDirectory

import numpy as np
from scipy.sparse import csr_matrix, diags

import cohesion, native, views
from native import dev, learn, short, subject_dev, training, reports, panel


@lru_cache(maxsize=131072)
def pieces(word):
    return views._parts(word)


def tokenize(text):
    return Counter(t for w in views._WORD.findall(text) if len(w)<=80 for t in pieces(w))


def blocks(path, data):
    # Small enough to avoid treating every term in a big file as related.
    yield tokenize(path)
    lines=data[:192*1024].decode(errors='replace').splitlines()
    for i in range(0,len(lines),16):
        part='\n'.join(lines[i:i+16])
        chunk=tokenize(part)
        for name in views._DECL.findall(part):
            chunk.update(2*pieces(name))
        if chunk:
            yield chunk


def normalize(x):
    return x / np.maximum(x.sum(axis=0,keepdims=True),1.e-12)


def rooted(x):
    return 1. / np.sqrt(np.maximum(1.,x))


def walk(q, source, paths):
    """Block x term sparse transition kernel. No model or label inputs."""
    vocab={}
    lengths=[]
    cols=[]
    vals=[]
    ptr=[0]
    for p in paths:
        start=len(ptr)
        for b in blocks(p,source[p]):
            for k,v in b.items():
                cols.append(vocab.setdefault(k,len(vocab)))
                vals.append(v)
            ptr.append(len(cols))
        lengths.append(len(ptr)-start)
    n=len(paths)
    if n==0 or not vocab:
        return np.zeros((n,24))
    # X[b,t] = sublinear frequency of term t in block b. Pooled files via R.
    bcount=len(ptr)-1
    x=csr_matrix((np.log1p(vals),cols,ptr),shape=(bcount,len(vocab)))
    r=csr_matrix((np.ones(bcount),(np.repeat(np.arange(n),lengths),np.arange(bcount))),shape=(n,bcount))
    df=(r@x).getnnz(axis=0)
    idf=np.log1p((n+.5)/(df+.5))
    offset=np.cumsum([0]+lengths[:-1])
    # Term -> block: compare term TF relative to block size then distribute
    # one vote among its occurrences. Path blocks get a structural emphasis.
    scaling=rooted(16.+x.sum(axis=1).A1)
    scaling[offset]*=2.
    evidence=diags(scaling)@x
    landing=evidence@diags(1./np.maximum(1.e-12,evidence.sum(axis=0).A1))
    seed=np.zeros((len(vocab),2))
    for i,text in enumerate((q.strip().split('\n',1)[0],q)):
        for k,v in tokenize(text).items():
            if k in vocab:
                seed[vocab[k],i]=np.log1p(v)*idf[vocab[k]]
    # Propagate only terms that aren't in the query and can bridge files.
    bridge=(seed[:,1]==0)&(df>=2)&(df <= max(2,n*.5))
    outgoing=x@diags(idf*bridge)
    outgoing=diags(1./np.maximum(1.,outgoing.sum(axis=1).A1))@outgoing
    transitions=outgoing.T.tocsr()
    def pool(m):
        mass=r@m
        peak=np.maximum.reduceat(m,offset,axis=0)
        return np.column_stack((mass,peak,m[offset]))
    initial=landing@normalize(seed)
    # Particularity: a dozen weak matches should not define a topic. For
    # each step use both consensus and maximum supporting passage scores.
    focus=normalize(initial**2)
    vote=transitions@focus
    cross=landing@vote
    twice=landing@(transitions@cross)
    # Independent corroboration: subtract *all* same-file return paths
    # from the 2-step landing mass without materializing dense transitions.
    returns=(r@landing).multiply((r@diags(focus[:,0]))@outgoing).sum(axis=1).A1
    other=(r@landing).multiply((r@diags(focus[:,1]))@outgoing).sum(axis=1).A1
    external=np.maximum(0.,r@cross-np.column_stack((returns,other)))
    # Size-adjusted lift compared with landing from a neutral start.
    expected=r@(landing@(transitions@np.full(bcount,1./bcount)))
    lift=external/(.5/n+expected[:,None])
    return np.column_stack((pool(initial),pool(cross),pool(twice),external,lift,r@focus))


def capture(q, files, row):
    paths=list(dict.fromkeys(f['path'] for key in ('files','core') for f in row[key]))
    scores=walk(q,files,paths)
    dev.require(scores.shape==(len(paths),24) and np.isfinite(scores).all(),'walk')
    lookup=dict(zip(paths,scores.astype(np.float32)))
    for key in ('files','core'):
        for f in row[key]:
            f['walk']=lookup[f['path']]
    del row['pairs']


def design(files, augmented):
    # Signed prior: distribute rank mass according to R^-1.25. Independent
    # of each stream's uncalibrated logits. Learn residuals within a slate.
    rank=np.arange(1,len(files)+1)
    x=native.design(files)
    a=x[:,[0,1,3,4,5,7,8,9,11,12,13,15,16,17,19,20,21,23,24,25,26,27,
           28,31,32,33,34,35,36,37,38,39,40,41,42,43,44,45,46,47,49]]
    a=np.log1p(np.clip(a,0,None))
    if augmented:
        w=np.array([f['walk'] for f in files])
        w=np.log1p(12*w/np.maximum(w.max(axis=0),1e-6))
        a=np.column_stack((a,w))
    a=(a-a.mean(axis=0))/(a.std(axis=0)+.20)
    return np.column_stack((-np.log(rank),rank==1,a)).astype(float)


def examples(rows, augmented):
    for row in rows:
        _,files=cohesion.view(row,'core')
        y=np.array([f['path'] in row['gold'] for f in files],float)
        if not y.any() or y.all():
            continue
        yield design(files,augmented),y/y.sum(),1.


def fit(rows):
    return [[cohesion.logistic(examples([r for r in rows if r['long']==flag],a),1.25)
             for flag in [False,True]] for a in [False,True]]


def order(weights,row,field,augmented):
    out=[f['path'] for f in row[field]]
    slots,files=cohesion.view(row,field)
    if len(files)>1:
        z=design(files,augmented)@weights
        for i,j in zip(slots,np.argsort(-z,kind='stable')):
            out[i]=files[j]['path']
    return out


def evaluate(models,rows,counts):
    for row in rows:
        for field in ('files','core'):
            orig=[f['path'] for f in row[field]]
            gold=set(row['gold'])-(set(row['tests']) if field=='core' else set())
            if not gold:
                continue
            for a,policy in enumerate(('control','walk')):
                paths=order(models[a][int(row['long'])],row,field,a)
                dev.require(sorted(paths)==sorted(orig) and len(paths)==len(set(paths)),'permutation')
                c=counts[policy][row['group']+'_'+field][row['repo']]
                c['queries']+=1
                c['multi']+=len(gold)>1
                c['ceiling']+=gold.issubset(orig)
                ok=[]
                for key,seq in [('base',orig),('model',paths)]:
                    ok.append(gold.issubset(seq[:10]))
                    c[key+'_all10']+=ok[-1]
                    c[key+'_multi10']+=ok[-1] and len(gold)>1
                    c[key+'_top1']+=bool(seq) and seq[0] in gold
                    c[key+'_rr_sum']+=next((1/i for i,p in enumerate(seq,1) if p in gold),0.)
                c['wins']+=ok==[False,True]
                c['losses']+=ok==[True,False]

def main():
    binary = Path(sys.argv[1]).resolve(strict=True)
    out = Path(sys.argv[2])
    subject_dev.check_pins()
    with TemporaryDirectory() as tmp:
        cache = Path(tmp)
        train = native.tagged('history_oof',short.history(binary,training.samples(cache),short.TRAIN_SHA),1441)
        train += native.tagged('report_oof',native.collect(binary,reports.samples(cache)),472)
        counts = defaultdict(lambda: defaultdict(lambda: defaultdict(Counter)))
        for tr,valid in learn.folds(train):
            evaluate(fit(tr),valid,counts)
        model = fit(train)
        (out/'model.json').write_text(json.dumps(model,allow_nan=False)+'\n')
        def test(rows):
            rows = list(rows)
            dev.require(not {r['repo'].lower() for r in train}&{r['repo'].lower() for r in rows},'overlap')
            evaluate(model,rows,counts)
        test(native.diagnostic(binary,cache))
        test(native.tagged('subject_dev',short.history(binary,subject_dev.samples(cache),subject_dev.EXPECTED_SHA256),514))
        test(native.tagged('python_dev',native.collect(binary,panel.samples(cache)),182))
        (out/'summary.json').write_text(json.dumps({k:native.summarize(v) for k,v in counts.items()},indent=2,allow_nan=False)+'\n')


if __name__=='__main__':
    try:
        main()
    except Exception as e:
        frame=traceback.extract_tb(e.__traceback__)[-1]
        raise SystemExit(f'{type(e).__name__} at {Path(frame.filename).name}:{frame.lineno}') from None
