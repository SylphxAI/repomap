"""Whole-report coverage on first-five-preserving slates."""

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
