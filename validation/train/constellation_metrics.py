"""Paired retrieval counts and oracle ceilings. Never export paths or repo IDs."""

from collections import Counter, defaultdict
import random


_SEED = 20261223
_DRAWS = 10_000
_DEPTHS = (1, 3, 5, 10)


def _bootstrap(clusters):
    """Query-weighted candidate minus control, resampling whole paired repos."""
    if not clusters:
        return None, None

    def delta(sample):
        # Recompute the denominator: repos need not have equal query counts.
        return 100 * sum(net for _, net in sample) / sum(n for n, _ in sample)

    rng = random.Random(_SEED)
    draws = sorted(delta(rng.choices(clusters, k=len(clusters))) for _ in range(_DRAWS))
    tail = _DRAWS // 40
    return delta(clusters), [draws[tail], draws[-tail - 1]]


def _validate(repo, gold, control, candidate, challengers):
    if not isinstance(repo, str) or not isinstance(gold, set) or not gold:
        raise ValueError('expected repo and nonempty gold set')
    if not all(isinstance(p, str) for p in gold):
        raise ValueError('invalid gold path')
    for paths in (control, candidate, challengers):
        if (not isinstance(paths, list) or len(paths) > 10
                or not all(isinstance(p, str) for p in paths) or len(set(paths)) != len(paths)):
            raise ValueError('expected up to ten distinct paths')
    if len(candidate) != len(control) or candidate[:5] != control[:5]:
        raise ValueError('changed budget or protected prefix')
    added = set(candidate).difference(control)
    if set(control).intersection(challengers) or len(added) > 3 or not added.issubset(challengers):
        raise ValueError('invalid challenger swap')


class Stats:
    """Accumulate counts, retaining only per-repo totals for the paired bootstrap."""

    def __init__(self):
        self._repos = defaultdict(Counter)
        self._rescues = {k: Counter() for k in _DEPTHS}

    def update(self, repo: str, gold: set[str], control: list[str], candidate: list[str],
               challengers: list[str]):
        _validate(repo, gold, control, candidate, challengers)
        counts = self._repos[repo]
        multi = len(gold) > 1
        counts['queries'] += 1
        counts['multi'] += multi
        before = gold.issubset(control)
        after = gold.issubset(candidate)
        for arm, paths, hit in [('control', control, before), ('candidate', candidate, after)]:
            counts[arm + '_all10'] += hit
            counts[arm + '_multi10'] += multi and hit
            counts[arm + '_top1'] += bool(paths) and paths[0] in gold
        if before != after:
            outcome = 'wins' if after else 'losses'
            counts[outcome] += 1
            counts['multi_' + outcome] += multi

        if before or len(gold) > 10:
            return
        counts['rescue_eligible'] += 1
        missing = gold.difference(control)
        # The oracle has ten slots, not the candidate's three-swap limit.
        # Retaining the prefix is feasible iff its union with gold fits.
        retain = len(gold.union(control[:5])) <= 10
        for k, totals in self._rescues.items():
            if missing.issubset(challengers[:k]):
                totals['potential'] += 1
                totals['retaining_first5' if retain else 'requires_protected_swap'] += 1

    def summary(self):
        """Raw hits over queries (multi10 over multi); undefined deltas/CIs are null."""
        groups = [self._repos[repo] for repo in sorted(self._repos)]
        total = Counter()
        for group in groups:
            total.update(group)
        result = {key: total[key] for key in (
            'queries', 'multi', 'control_all10', 'candidate_all10', 'control_multi10',
            'candidate_multi10', 'control_top1', 'candidate_top1', 'wins', 'losses',
            'multi_wins', 'multi_losses', 'rescue_eligible')}
        for metric, denominator, prefix in [('all10', 'queries', ''), ('multi10', 'multi', 'multi_')]:
            clusters = [(g[denominator], g[prefix + 'wins'] - g[prefix + 'losses'])
                        for g in groups if g[denominator]]
            result[prefix + 'projects'] = len(clusters)
            result[prefix + 'project_win'] = sum(net > 0 for _, net in clusters)
            result[prefix + 'project_loss'] = sum(net < 0 for _, net in clusters)
            result[metric + '_delta_pp'], result[metric + '_ci95_pp'] = _bootstrap(clusters)
        # Every valid pair preserves the first hit, hence every bootstrap draw ties.
        result['top1_delta_pp'] = 0.0 if groups else None
        result['top1_ci95_pp'] = [0.0, 0.0] if groups else None
        result['bootstrap'] = dict(unit='repo', draws=_DRAWS, seed=_SEED)
        result['rescue'] = {
            str(k): {key: totals[key] for key in ('potential', 'retaining_first5', 'requires_protected_swap')}
            for k, totals in self._rescues.items()}
        return result
