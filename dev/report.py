import json, sys
rows = [json.loads(line) for line in open(sys.argv[1])]
for query in ['report', 'subject']:
    for subset in [rows, [r for r in rows if r['targets'] > 1]]:
        print(query, len(subset), 'Acc1, All5, All10, Recall10, RR10')
        for arm in rows[0][query]:
            y = [r[query][arm] for r in subset]
            print(arm, *[round(sum(v[k] for v in y)/(len(y) if k in ['recall10','rr10'] else 1),4) for k in ['acc1', 'all5', 'all10', 'recall10', 'rr10']])
