"""Local ancestor edit-set hypotheses, no per-case feedback."""
from collections import Counter, defaultdict
from itertools import combinations
from math import sqrt


def assemble(history, excluded):
    groups = Counter()
    incidence = Counter()
    for i,(_,paths) in enumerate(history):
        scope = frozenset(paths-excluded)
        if 1<=len(scope)<=10:
            weight = 1/(1+i/800)
            groups[scope] += weight
            for path in scope:
                incidence[path] += weight
    return groups,incidence


def hypotheses(paths, assembled):
    """Assign mass to joint sets by compatibility with the native ranking.

    Sample a predicted seed by reciprocal depth, then an ancestral edit which
    contains it. Downweight large edits and upweight corroborating matches.
    No history is equivalent to an empty posterior component.
    """
    groups,incidence = assembled
    focus = {p:1/(1+i)**1.25 for i,p in enumerate(paths[:10])}
    affinity = {p:1/(1+i/5) for i,p in enumerate(paths)}
    weighted = {}
    for scope,count in groups.items():
        support = sorted(scope.intersection(focus))
        if not support or len(scope)==1:
            continue
        corroboration = sum(affinity.get(p,0) for p in sorted(scope))
        mass = sum(focus[p]*(1+corroboration-affinity[p])**2/(2+incidence[p]) for p in support)
        weighted[scope] = count*mass/sqrt(len(scope)-1)
    return weighted


def predict(paths, weights):
    # Singleton prior plus one posterior family of multi-edit events. Exhaust
    # all <=3 changes to a 10-slot result with five protected slots and 12
    # challengers. Score complete events, not the sum of path marginals.
    control = paths[:10]
    seen = set(control)
    if len(seen)!=len(control):
        raise ValueError('duplicate file')
    mass = sum(weights.values())
    marginal = defaultdict(float)
    for scope,w in weights.items():
        for p in sorted(scope-seen):
            marginal[p] += w
    challengers = sorted(marginal,key=lambda p:(-marginal[p],p))[:12]
    if not challengers or len(control)<6:
        return control,challengers
    prior = {p:1/(1+i)**1.25 for i,p in enumerate(paths)}
    items = set(control+challengers)
    cost = sum(prior.values())
    # Sparse list to avoid 2**22 memory or iteration: charge missed events
    # conditional on the removals, then look up subsets of the additions.
    factor = .35/mass
    terms = [(s & seen,s-seen,w*factor) for s,w in weights.items() if s.issubset(items)]
    best = -1.
    winner = None
    for k in range(min(3,len(control)-5,len(challengers))+1):
        for remove in combinations(control[5:],k):
            survivors = [p for p in control if p not in remove]
            bonus = Counter()
            for anchors,extra,w in terms:
                if anchors.isdisjoint(remove) and len(extra)<=k:
                    bonus[extra] += w
            kept = .65*sum(prior[p] for p in survivors)/cost
            for add in combinations(challengers,k):
                utility = kept+.65*sum(prior.get(p,0) for p in add)/cost
                for j in range(k+1):
                    for part in combinations(add,j):
                        utility += bonus[frozenset(part)]
                if utility>best:
                    best = utility
                    winner = survivors+list(add)
    return winner,challengers
