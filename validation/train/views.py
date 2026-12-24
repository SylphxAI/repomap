"""Query-conditioned sparse evidence over whole candidate files (validation only)."""
from collections import Counter, defaultdict
from functools import lru_cache
from math import log, sqrt
import re

KEYS = tuple('v_' + key for key in (
    'title', 'marked', 'code', 'trace', 'prose', 'repeat', 'whole', 'density',
    'declared', 'owner', 'named', 'path', 'frames', 'ordered', 'phrase',
    'passage', 'focus', 'bridge', 'joint', 'pair_lift', 'pair_cover', 'echo',
))
_WORD = re.compile(r'\w{2,}')
_PART = re.compile(r'_+|(?<=[a-z0-9])(?=[A-Z])|(?<=[A-Z])(?=[A-Z][a-z])')
_DECL = re.compile(r'\b(?:def|fn|func|class|type|interface|enum|trait|struct|function|const|let|var|module)\s+(\w+)')
_TRACE = re.compile(r'File ["\']|\b\w+:\d+\b|\bat [\w.$]+\(|Traceback')
_MARK = re.compile(r'''`[^`\n]+`|"[^"\n]+"|(?<!\w)'[^'\n]+' ''', re.X)
_STOP = set('''the for from and that this these those with when which then does into
is it in on of at as to or by if be an are was can not but have has had could
would should what how why you your its they were will just do my we so there
fix fixes bug issue error add update use using used new return true false none
self this def class import file line code try else except function const var let'''.split())


def _singular(s):
    if len(s) > 4 and s.endswith('s') and not s.endswith(('ss', 'us', 'is')):
        return s[:-1]
    return s


def _parts(word):
    # Keep both the compound and its constituents. Don't conflate short APIs.
    raw = word.lower()
    if '_' not in word and word == raw:
        return (_singular(raw),) if len(raw) >= 2 and raw not in _STOP and not raw.isdigit() else ()
    items = [raw] + [s.lower() for s in _PART.split(word) if s]
    return tuple(dict.fromkeys(_singular(s)
                               for s in items if len(s) >= 2 and s not in _STOP
                               and not s.isdigit() and s.strip('_')))


def _query(text):
    groups = defaultdict(set)
    terms = Counter()
    pairs = set()
    fenced = False
    for i, line in enumerate(text.strip().splitlines()):
        if line.lstrip().startswith(('```', '~~~')):
            fenced = not fenced
            continue
        trace = _TRACE.search(line)
        code = fenced or line.startswith(('    ', '\t', '>>>'))
        for quote in _MARK.findall(line):
            for word in _WORD.findall(quote):
                groups['marked'].update(_parts(word))
        prev = None
        for m in _WORD.finditer(line):
            word = m[0]
            parts = _parts(word)
            if not parts:
                continue
            technical = (code or len(parts) > 1 or '_' in word or word.isupper()
                         or line[m.end():m.end()+1] == '(' or line[m.start()-1:m.start()] == '.')
            groups['trace' if trace else 'code' if technical else 'prose'].update(parts)
            if not i and m.start() < 240:
                groups['title'].update(parts)
            terms.update(parts)
            # A compound also proposes a phrase, e.g. parseHeader -> parse header.
            for part in parts[1:] or parts:
                if prev and prev != part:
                    pairs.add((prev, part))
                prev = part
    groups['repeat'] = {t for t, n in terms.items() if n > 1}
    return terms, groups, pairs


def _scan(path, body, lookup, pairs):
    counts = Counter()
    blocks = defaultdict(set)
    edges = {}
    last = -100
    prev = None
    for m in _WORD.finditer(body):
        match = lookup(m[0])
        if not match:
            continue
        pos = m.start()
        counts.update(match)
        blocks[pos // 384].update(match)
        # Do not let the whole identifier obstruct an incoming phrase.
        if len(match) > 1 and _singular(m[0].lower()) == match[0]:
            match = match[1:]
        for term in match:
            if pos - last <= 96 and (prev, term) in pairs:
                edge = prev, term
                edges[edge] = max(edges.get(edge, 0.), 1. / (1 + max(0, pos-last-3)/12))
            prev = term
            last = m.end()
    declared = {t for name in _DECL.findall(body) for t in lookup(name)}
    named = {t for word in _WORD.findall(path) for t in lookup(word)}
    return counts, blocks, edges, declared, named, len(body)


def _passages(x, blocks, weight, title, title_mass, rest_mass, total, covered):
    """Overlapping windows one block apart; skip empty leading blocks."""
    best = bridge = joint = 0.
    winner = -3
    local = []
    for i, block in blocks.items():
        window = sorted(block.union(blocks.get(i+1, ())))
        a = sum(weight[t] for t in window if t in title)
        b = sum(weight[t] for t in window if t not in title)
        score = a + b
        local.append((i, score))
        if score > best:
            best, winner = score, i
        bridge = max(bridge, sqrt((a/title_mass)*(b/rest_mass)))
        # Evidence left after removing the single strongest explanation.
        joint = max(joint, score - max(weight[t] for t in window))
    second = max((s for i, s in local if abs(i-winner) > 1), default=0.)
    x['v_passage'] = best / total
    x['v_focus'] = best / (covered or 1.)
    x['v_bridge'] = bridge
    x['v_joint'] = joint / total
    x['v_echo'] = second / total


def augment(query: str, files: dict[str, bytes], hits: list[dict]) -> None:
    """Append bounded floats. No state or document vocabulary survives a call."""
    if not hits:
        return
    for hit in hits:
        hit['x'].update(dict.fromkeys(KEYS, 0.))
    terms, groups, pairs = _query(query)
    if not terms:
        return

    @lru_cache(maxsize=32768)
    def lookup(word):
        return tuple(t for t in _parts(word) if t in terms)

    docs = []
    df, df_decl, df_pair = Counter(), Counter(), Counter()
    for hit in hits:
        path = hit['path']
        doc = _scan(path, files.get(path, b'').decode('utf8', 'replace'), lookup, pairs)
        docs.append(doc)
        counts, _, edges, declared, named, _ = doc
        df.update(named.union(counts))
        df_decl.update(declared)
        df_pair.update(edges.keys())
    n = len(docs)
    weight = {t: (.35 + log((n + 1) / (df[t] + 1))) * (1 + .3*log(min(5, terms[t])))
              for t in terms if df[t]}
    if not weight:
        return
    total = sum(weight.values())
    mean_len = sum(d[-1] for d in docs) / n or 1
    groups = {k: sorted(v.intersection(weight)) for k, v in groups.items()}
    group_mass = {k: sum(weight[t] for t in group) for k, group in groups.items()}
    title = set(groups.get('title', ()))
    rest = weight.keys() - title
    title_mass = sum(weight[t] for t in sorted(title)) or 1.
    rest_mass = sum(weight[t] for t in sorted(rest)) or 1.
    edge_w = {e: sqrt(weight[e[0]] * weight[e[1]]) for e in sorted(df_pair)}
    pair_mass = sum(edge_w.values()) or 1.
    frames = (line for line in query.splitlines() if _TRACE.search(line))
    trace_lines = '\n'.join(frames).replace('\\', '/').lower()

    literal = query.lower().replace('\\', '/')
    for hit, (counts, blocks, edges, declared, named, size) in zip(hits, docs):
        x = hit['x']
        for key, group in groups.items():
            if group:
                x['v_' + key] = sum(weight[t] for t in group if t in counts) / group_mass[key]
        covered = sum(weight[t] for t in counts)
        x['v_whole'] = covered / total
        penalty = .4 + 1.2 * size / mean_len
        x['v_density'] = sum(weight[t] * c / (c + penalty) for t, c in counts.items()) / total
        x['v_declared'] = sum(weight[t] for t in sorted(declared)) / total
        # Distinguish providers from clients even for a ubiquitous public name.
        x['v_owner'] = max((1 - df_decl[t] / (df[t] + 1) for t in declared), default=0.)
        x['v_named'] = sum(weight[t] for t in sorted(named)) / total
        path = hit['path'].lower()
        leaf = path.rsplit('/', 1)[-1]
        if leaf:
            x['v_path'] = float(path in literal)
            x['v_frames'] = 1. if path in trace_lines else .5 if leaf in trace_lines else 0.
        x['v_ordered'] = sum(edge_w[e] * v for e, v in edges.items()) / pair_mass
        x['v_phrase'] = max(edges.values(), default=0.)
        # Pair specificity beyond what either endpoint explains by itself.
        lift = {e: 1 - df_pair[e] / min(df[e[0]], df[e[1]]) for e in edges}
        x['v_pair_lift'] = max(lift.values(), default=0.)
        x['v_pair_cover'] = sum(edge_w[e] * v for e, v in lift.items()) / pair_mass
        _passages(x, blocks, weight, title, title_mass, rest_mass, total, covered)
        for key in KEYS:
            x[key] = min(1., max(0., x[key]))
