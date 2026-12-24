"""One fixed cross-encoder screen. Training diagnostics only."""
import argparse
from collections import Counter
from hashlib import sha256
import json
from pathlib import Path

import numpy as np
import torch
from torch import nn
from torch.nn import functional as F
from transformers import BertConfig,BertModel
from safetensors.torch import load_file

from align_data import LIMIT,WIDTH,tokenizer,DIGEST
import lattice_fit as lf


def backbone(path):
    tokenizer(path) # check all checkpoint digests, including config
    model = BertModel(BertConfig.from_json_file(path/'config.json'),add_pooling_layer=False)
    state = load_file(path/'model.safetensors')
    model.load_state_dict({k[5:]:v for k,v in state.items() if k.startswith('bert.')
                           and not k.startswith('bert.pooler.')})
    return model


class Cross(nn.Module):
    def __init__(self,encoder):
        super().__init__()
        self.encoder = encoder
        self.token = nn.Linear(128,1)
        self.cls = nn.Sequential(nn.Linear(128,16),nn.Tanh())
        self.file = nn.Linear(18,1)
        self.ranker = lf.Ranker('joint',extra=20)

    def evidence(self,ids,segments,code):
        states = self.encoder(input_ids=ids,token_type_ids=segments,
                              attention_mask=ids.ne(0)).last_hidden_state
        logits = self.token(states).squeeze(-1).masked_fill(~code,-10000.)
        peak = logits.amax(1).masked_fill(~code.any(1),0.)
        mean = (logits*code).sum(1)/code.sum(1).clamp(min=1)
        feat = torch.cat([self.cls(states[:,0]),peak[:,None],mean[:,None]],1)
        score = self.file(feat)
        return torch.cat([feat,score,torch.ones_like(score)],1),logits

    def forward(self,x,m,z,valid,ids,segments,code):
        mask = valid[:,:LIMIT]
        pair,token = self.evidence(ids[mask],segments[mask],code[mask])
        extra = x.new_zeros(*mask.shape,pair.shape[-1])
        extra[mask] = pair
        evidence = F.pad(extra,(0,0,0,valid.shape[1]-mask.shape[1]))
        line = x.new_full(code.shape,-10000.)
        line[mask] = token
        return self.ranker(x,m,z,valid,evidence),extra[:,:,-2],line


def inputs(pairs):
    return pairs[:,:,0].long(),pairs[:,:,1].long(),pairs[:,:,2]>0


def focus_loss(line,edited):
    truth = edited.flatten(1).float()
    count = truth.sum(1)
    per = -(line.flatten(1).log_softmax(1)*truth).sum(1)/count.clamp(min=1)
    return per.sum()/(count>0).sum().clamp(min=1)


def train_loss(model,block):
    x,m,z,v,y,pairs = block
    labels = y[:,:-1]
    if isinstance(model,Cross):
        full,file,line = model(x,m,z,v,*inputs(pairs))
        return (lf.loss(full,labels,v)+.5*lf.loss(file,labels[:,:LIMIT],v[:,:LIMIT])+
                .25*focus_loss(line,pairs[:,:,2]==2))
    return lf.loss(model(x,m,z,v),labels,v)


def fit(data,model_path):
    torch.manual_seed(3840)
    tag = 'align' if model_path else 'control'
    if model_path:
        model = Cross(backbone(model_path))
        params = [{'params':model.encoder.parameters(),'lr':.00008},
                  {'params':[p for name,p in model.named_parameters() if not name.startswith('encoder.')]}]
        ranker = model.ranker
    else:
        ranker = model = lf.Ranker('joint')
        params = model.parameters()
    x,m,_,valid,_,_ = data
    ranker.normalize(x,m,valid)
    opt = torch.optim.AdamW(params,lr=.001)
    gen = torch.Generator().manual_seed(3840)
    for epoch in range(4):
        for step,ix in enumerate(torch.randperm(len(x),generator=gen).split(4)):
            opt.zero_grad(set_to_none=True)
            cost = train_loss(model,[d[ix] for d in data])
            cost.backward()
            if not torch.isfinite(cost):
                raise ValueError('loss not finite')
            nn.utils.clip_grad_norm_(model.parameters(),1.,error_if_nonfinite=True)
            opt.step()
            if step%200==0:
                print(tag,epoch+1,step,flush=True)
    return model.eval()


def read(args,indices):
    data = lf.read(args.lattice,indices)
    valid,y = data[3:]
    pairs = np.zeros((len(y),LIMIT,3,WIDTH),np.int32)
    j = 0
    for i in indices:
        with (args.pairs/f'{i}.data').open('rb') as f:
            while f.peek(1):
                d = np.load(f,allow_pickle=False)
                n = int(valid[j,:LIMIT].sum())
                if (d.dtype!=np.uint16 or d.shape!=(n,3,WIDTH) or not np.all(d[:,0,0]==101)
                        or d[:,0].max()>=30522 or d[:,1].max()>1 or d[:,2].max()>2
                        or np.any((d[:,2]>0) & ((d[:,0]==0) | (d[:,1]==0)))
                        or np.any((d[:,2]==2).any(1) & ~y[j,:n].bool().numpy())):
                    raise ValueError('invalid token arrays')
                pairs[j,:n] = d
                j += 1
    if j!=len(valid):
        raise ValueError('input lengths differ')
    return *data,torch.from_numpy(pairs)


@torch.inference_mode()
def screen(data,align,control):
    c = Counter(nonempty=len(data[0]),multi_nonempty=int((data[4][:,-1]>1).sum()))
    for x,m,z,v,y,pairs in zip(*(d.split(4) for d in data),strict=True):
        scores,_,line = align(x,m,z,v,*inputs(pairs))
        edited = (pairs[:,:,2]==2).flatten(1)
        c['with_token'] += int(edited.any(1).sum())
        c['token_hit'] += int(edited.gather(1,line.flatten(1).argmax(1,keepdim=True)).sum())
        success = {'native':y[:,:10].sum(1)==y[:,-1]}
        for k,logits in [('control',control(x,m,z,v)),('align',scores)]:
            chosen = lf.order(logits,v)
            success[k] = (y[:,:-1]*v).gather(1,chosen).sum(1)==y[:,-1]
        for k,ok in success.items():
            c[k+'_all10'] += int(ok.sum())
            c[k+'_multi10'] += int((ok & (y[:,-1]>1)).sum())
            c[k+'_wins'] += int((success['align'] & ~ok).sum())
            c[k+'_losses'] += int((ok & ~success['align']).sum())
    for k in ('control','native'):
        c[k+'_better'] = int(c[k+'_wins']>c[k+'_losses'])
        c[k+'_worse'] = int(c[k+'_wins']<c[k+'_losses'])
    return c


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for k in ['pairs','lattice','model','out']:
        parser.add_argument(k,type=Path)
    args = parser.parse_args()
    cf = lf.cf
    cf.src.check()
    torch.set_num_threads(6)
    torch.use_deterministic_algorithms(True)
    prior = json.loads(Path('lattice/screen.json').read_bytes())
    learn,held = prior['fit_indices'],prior['held_indices']
    report = {'fit_indices':learn,'held_indices':held,'pretrained':DIGEST,'digests':{}}
    for i in range(len(cf.PINS)):
        if sha256((args.lattice/f'{i}.data').read_bytes()).hexdigest()!=prior['digests'][str(i)]:
            raise ValueError('lattice drift')
        report['digests'][str(i)] = sha256((args.pairs/f'{i}.data').read_bytes()).hexdigest()
    data = read(args,learn)
    test = [read(args,[i]) for i in held]
    report['training'] = {'enrolled':sum(cf.EXPECTED[cf.PINS[i][0]][0] for i in learn),
                          'nonempty':len(data[0]),'files':int(data[3].sum()),
                          'pairs':int(data[3][:,:LIMIT].sum())}
    control = fit(data,None)
    align = fit(data,args.model)
    stats = Counter()
    for i,block in zip(held,test,strict=True):
        stats.update(screen(block,align,control))
        n,multi = cf.EXPECTED[cf.PINS[i][0]][:2]
        stats.update(projects=1,queries=n,multi=multi)
    report['held'] = stats
    with args.out.open('x') as out:
        out.write(json.dumps(report,indent=2,allow_nan=False)+'\n')


if __name__=='__main__':
    main()
