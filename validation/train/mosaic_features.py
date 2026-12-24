"""Bounded, source-only features for locating both edges of an edit span."""

import re
from collections import Counter

import numpy as np


FEATURES = (
    'position', 'near_start', 'near_end', 'width', 'indent', 'blank',
    'comment', 'annotation', 'import', 'declaration', 'control', 'exit',
    'assignment', 'call', 'string', 'number', 'opens', 'closes', 'comma', 'semicolon',
    'tokens', 'distinct_fraction', 'singleton_fraction', 'rarity', 'unique_line',
    'line_rarity', 'local_novelty', 'shared_before', 'shared_after',
    'whole_hits', 'hits', 'coverage', 'precision', 'rarest_hit', 'rare_mass',
    'pair', 'quoted', 'first_hit', 'subject_hit', 'line_number', 'explicit_line',
    'anchor_before', 'anchor_after', 'indent_in', 'indent_out',
    'blank_before', 'blank_after', 'opens_before', 'closes_after',
    'declaration_before', 'declaration_after', 'match_before', 'match_after',
    'context_before', 'context_after', 'last_declaration_match',
)
F = len(FEATURES)
_COL = {name: i for i, name in enumerate(FEATURES)}
_MAX_BYTES = 512
_MAX_QUERY = 8192
_WORD = re.compile(r'\w+')
_CAMEL = re.compile(r'(?<=[a-z0-9])(?=[A-Z])|(?<=[A-Z])(?=[A-Z][a-z])')
_NUMBER = re.compile(r'(?<!\w)[0-9]{1,7}\b')
_LOCATION = re.compile(r'(?:\blines?\s*[:#]?\s*|:|\bL|#L)([0-9]{1,7})\b', re.I)
_QUOTED = re.compile(r'''[`'\"](\w+)[`'\"]''')
_ASSIGN = re.compile(r'(?<![=<>!])=(?![=>])')
_CALL = re.compile(r'[\w>\]]\s*\(')
_IMPORT = re.compile(r'^(?:export\s+)?(?:import|use|from|include|#include|require|package|using|mod)\b')
_DECL = re.compile(r'^(?:(?:pub|public|private|protected|export|default|static|abstract|async|unsafe|final)\s+)*'
                   r'(?:fn|def|func|function|class|type|struct|enum|trait|impl|interface|record|namespace|module)\b')
_CONTROL = frozenset('if elif else unless switch case match when for while loop do try catch except finally with guard'.split())
_EXIT = frozenset('return yield raise throw break continue panic assert await'.split())


def _terms(words):
    """Keep whole identifiers and expose subwords, including acronym boundaries."""
    terms = set()
    for word in words:
        terms.add(word.lower())
        if '_' in word or not word.islower():
            parts = word if word.islower() or word.isupper() else _CAMEL.sub('_', word)
            terms.update(parts.lower().split('_'))
    terms.discard('')
    return terms


def _anchors(query, n, out):
    # Distinguish bare numbers (often versions or literals) from stack locations.
    for regex, key in ((_NUMBER, 'line_number'), (_LOCATION, 'explicit_line')):
        for value in regex.findall(query):
            k = int(value)
            if 1 <= k <= n:
                out[k - 1, _COL[key]] = 1
    anchors = np.flatnonzero(out[:, _COL['line_number']] + out[:, _COL['explicit_line']])
    if anchors.size:
        idx = np.arange(n)
        loc = anchors.searchsorted(idx)
        prev = np.maximum(0, loc - 1)
        following = anchors.searchsorted(idx, side='right')
        mask = loc > 0
        out[mask, _COL['anchor_before']] = 1 / (idx[mask] - anchors[prev[mask]])
        mask = following < len(anchors)
        out[mask, _COL['anchor_after']] = 1 / (anchors[following[mask]] - idx[mask])


def encode(query: str, path: str, text: bytes) -> np.ndarray:
    """Row i describes physical line i+1. Path is deliberately not a predictor.

    Only LF delimits lines. Lexical and line-identity features use capped UTF-8
    prefixes; indentation counts tabs as four spaces. All values are in [-1, 1].
    """
    lines = text.split(b'\n')
    if not lines[-1]:
        lines.pop()
    n = len(lines)
    out = np.zeros((n, F), np.float32)
    if not n:
        return out
    query = query[:_MAX_QUERY]
    qwords = _WORD.findall(query)
    whole = {w.lower() for w in qwords}
    target = _terms(qwords)
    subject = _terms(_WORD.findall(query.partition('\n')[0]))
    quoted = {w.lower() for w in _QUOTED.findall(query)}
    qseq = list(map(str.lower, qwords))
    pairs = set(zip(qseq, qseq[1:]))
    _anchors(query, n, out)

    # Count document frequency by *line*, not by occurrence within the line.
    freq = Counter()
    codes = []
    word_lists = []
    terms = [set(), set()]
    indents = []
    for raw in lines:
        prefix = raw[:_MAX_BYTES]
        left = prefix.lstrip()
        pad = prefix[:len(prefix) - len(left)]
        indents.append(min(48, len(pad) + 3 * pad.count(b'\t')))
        code = left.rstrip().decode('utf-8', 'replace')
        codes.append(code)
        words = _WORD.findall(code)
        word_lists.append(list(map(str.lower, words)))
        tokens = _terms(words)
        terms.append(tokens)
        freq.update(tokens)
    terms.extend((set(), set()))
    counts = Counter(codes)
    rarity = {t: 1 / count for t, count in freq.items()}
    reachable = max(1, len(target.intersection(freq)))
    rows = []
    last_decl = 0.0
    for i, (code, words, indent) in enumerate(zip(codes, word_lists, indents)):
        tokens = terms[i + 2]
        size = max(1, len(tokens))
        hits = tokens & target
        hit_weights = [rarity[t] for t in hits]
        first = words[0] if words else ''
        declaration = bool(_DECL.match(code))
        novel = tokens.difference(terms[i], terms[i + 1], terms[i + 3], terms[i + 4])
        rows.append((
            i / max(1, n - 1), 1 / (i + 1), 1 / (n - i), min(len(code), 128) / 128,
            indent / 48, not code, code.startswith(('#', '//', '/*', '*', '--', '<!--')),
            code.startswith(('@', '#[')), bool(_IMPORT.match(code)), declaration,
            first in _CONTROL, first in _EXIT, bool(_ASSIGN.search(code)), bool(_CALL.search(code)),
            '"' in code or "'" in code or '`' in code, bool(_NUMBER.search(code)),
            code.endswith(('{', '(', '[', ':', '=>')), code.startswith(('}', ')', ']')) or first == 'end',
            code.endswith(','), code.endswith(';'), min(len(words), 24) / 24,
            len(set(words)) / max(1, len(words)), sum(freq[t] == 1 for t in tokens) / size,
            sum(rarity[t] for t in tokens) / size, counts[code] == 1, 1 / counts[code],
            len(novel) / size, len(tokens & terms[i + 1]) / size, len(tokens & terms[i + 3]) / size,
            min(4, len(whole.intersection(words))) / 4, min(6, len(hits)) / 6,
            len(hits) / reachable, len(hits) / size, max(hit_weights, default=0),
            min(3, sum(hit_weights)) / 3, bool(hits and not pairs.isdisjoint(zip(words, words[1:]))),
            not quoted.isdisjoint(tokens), first in target, not subject.isdisjoint(tokens),
        ))
        out[i, _COL['last_declaration_match']] = last_decl
        last_decl = float(bool(hits)) if declaration else last_decl * 0.97
    out[:, :_COL['line_number']] = rows

    # Preserve direction: entering a block and leaving it are distinct signals.
    delta = np.diff(out[:, _COL['indent']])
    out[1:, _COL['indent_in']] = delta
    out[:-1, _COL['indent_out']] = delta
    for src, before, after in (('blank', 'blank_before', 'blank_after'),
                               ('declaration', 'declaration_before', 'declaration_after'),
                               ('hits', 'match_before', 'match_after')):
        out[1:, _COL[before]] = out[:-1, _COL[src]]
        out[:-1, _COL[after]] = out[1:, _COL[src]]
    out[1:, _COL['opens_before']] = out[:-1, _COL['opens']]
    out[:-1, _COL['closes_after']] = out[1:, _COL['closes']]
    for d in range(1, min(n, 6)):
        strength = out[:, _COL['rare_mass']] / d
        out[d:, _COL['context_before']] += strength[:-d] * 0.4
        out[:-d, _COL['context_after']] += strength[d:] * 0.4
    return out
