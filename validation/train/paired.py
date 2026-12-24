"""Whole-task and old-side hit metrics. No credit for insertion-only rows."""


def update(counts, raw, proposed, gold, *, prefix=False):
    def paths(hits):
        return list(dict.fromkeys(h['path'] for h in hits))
    expected = paths(raw)
    if prefix:
        expected = expected[:len(paths(proposed))]
        if raw and not proposed:
            raise ValueError('empty slate')
    if len(proposed) > 10 or expected != paths(proposed):
        raise ValueError('interval comparison changed file order or budget')
    labels = [(path, a, b) for path, spans in gold.items() for a, b in spans]
    if not labels:
        counts['insertion_only'] += 1
        return
    counts['eligible'] += 1
    counts['labels'] += len(labels)
    multi = len(gold) > 1
    counts['multi'] += multi
    for name in ('exact', 'overlap'):
        flags = []
        for arm, hits in [('raw', raw), ('proposed', proposed)]:
            if name == 'exact':
                counts[arm+'_slots'] += len(hits)
                counts[arm+'_lines'] += sum(h['end']-h['start']+1 for h in hits)
            n = sum(any(h['path'] == p and (
                (h['start'], h['end']) == (a,b) if name == 'exact'
                else h['start'] <= b and h['end'] >= a) for h in hits) for p,a,b in labels)
            key = arm+'_'+name
            counts[key+'_any'] += n > 0
            counts[key+'_multi_any'] += multi and n > 0
            counts[key+'_all_old'] += n == len(labels)
            counts[key+'_multi_all_old'] += multi and n == len(labels)
            counts[key+'_labels'] += n
            flags.append(n > 0)
        counts[name+'_wins'] += flags == [False, True]
        counts[name+'_losses'] += flags == [True, False]
