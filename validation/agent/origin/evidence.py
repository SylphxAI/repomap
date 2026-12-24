"""Local Go selector hints for a syntax-only candidate list. No type checker.

Scores are ordinal: explicit receiver, local match, unknown, typed mismatch.
A factory name can lend support, but never by itself rules a call out. Aliases,
embedding and data flow are outside this lexical baseline.
"""
from pathlib import Path
import re
from typing import NamedTuple


_WORD = rb'[\w\x80-\xff]+'
_LEX = re.compile(rb'//[^\n]*|/\*.*?(?:\*/|\Z)|`[^`]*`|"(?:\\.|[^"\\])*"|'
                  rb"'(?:\\.|[^'\\])*'|" + _WORD + rb'|:=|\S', re.S)


class _Token(NamedTuple):
    text: bytes
    pos: int
    inner: tuple = ()


def _prefix(root, site):
    """Group balanced delimiters; leave scopes containing the site open."""
    path = (root / site['File']).resolve()
    if not path.is_relative_to(root.resolve()) or path.suffix != '.go':
        raise ValueError('not a package source file')
    data = path.read_bytes()[:site['Offset']]
    line = int(site['Caller'].rsplit('#', 1)[0].rsplit(':', 1)[1])
    start = sum(len(s)+1 for s in data.split(b'\n', line-1)[:-1])
    stack, tokens = [], []
    for match in _LEX.finditer(data, start):
        word = match.group()
        if word.startswith((b'//', b'/*')):
            continue
        if word in (b'(', b'{', b'['):
            stack.append(tokens)
            tokens = []
        if word in (b')', b'}', b']') and stack:
            first = tokens[0]
            group = _Token(first.text + word, first.pos, tuple(tokens[1:]))
            tokens = stack.pop()
            tokens.append(group)
        else:
            tokens.append(_Token(word, match.start()))
    return data, [token for scope in [*stack, tokens] for token in scope]


def _target(root, t):
    _, words = _prefix(root, t['Def'])
    if not words or words[-1].text != b'()':
        return None
    # (name *Type[P]) or just (Type), including unnamed pointer receivers.
    receiver = words[-1].inner
    while receiver and receiver[-1].text == b'()':
        receiver = receiver[-1].inner
    names = [x.text for x in receiver if re.fullmatch(_WORD, x.text)]
    return names[-1] if names else None


def _typed(words, target, level=1):
    """A named type at the start of a declaration; not an element type."""
    if words and words[0].text == b'*':
        words = words[1:]
    if not words or not re.fullmatch(_WORD, words[0].text):
        return 0
    if words[0].text in (b'map', b'chan', b'func', b'struct', b'interface'):
        return 0
    if len(words) > 1 and words[1].text == b'.':
        return -1  # qualified, not package-local
    return level if words[0].text == target else -1


def _constructed(words, target, level=1):
    """Simple T{}, &T{}, new(T) and factory calls; don't follow chains."""
    if words and words[0].text == b'&':
        words = words[1:]
    if len(words) < 2:
        return 0
    name = words[0].text
    end = 2 if words[1].text == b'[]' else 1
    if end >= len(words) or (len(words) > end+1 and words[end+1].text == b'.'):
        return 0
    if words[end].text == b'{}':
        return _typed(words, target, level)
    if words[end].text == b'()':
        if name == b'new':
            return _typed(words[end].inner, target, level)
        suffix = target[:1].upper() + target[1:]
        if name == target or name in (b'New'+suffix, b'new'+suffix, b'Make'+suffix, b'make'+suffix):
            return 1
    return 0


def _after_names(words, j):
    # Grouped parameters/locals, e.g. a, b *T.
    j += 1
    while j+1 < len(words) and words[j].text == b',' and re.fullmatch(_WORD, words[j+1].text):
        j += 2
    return j


def _binding(words, name, target):
    """Search backwards, including parameters of enclosing function literals."""
    for i in reversed(range(len(words))):
        token = words[i]
        if token.text == b'func':
            for k in range(i+1, len(words)):
                if words[k].text in (b'{', b'{}'):
                    break
            else:
                continue
            if words[k].text == b'{}':  # completed function literal
                continue
            for j in range(i+1, k):
                if words[j].text != b'()':
                    continue
                params = words[j].inner
                for p, arg in enumerate(params):
                    if arg.text == name and (p == 0 or params[p-1].text == b','):
                        method = j == i+1 and j+2 < k and words[j+2].text == b'()'
                        level = 2 if method else 1
                        return _typed(params[_after_names(params, p):], target, level), None
        if token.text != name:
            continue
        j = _after_names(words, i)
        if j >= len(words):
            continue
        first = i
        while first >= 2 and words[first-1].text == b',':
            first -= 2
        declared = first > 0 and words[first-1].text == b'var'
        if words[j].text == b':=' or (declared and words[j].text == b'='):
            # A completed control block may have ended this binding's lifetime.
            if first and words[first-1].text in (b'if', b'for', b'switch'):
                if any(w.text == b'{}' for w in words[j+1:]):
                    return 0, None
            score = _constructed(words[j+1:j+6], target) if first == i else 0
            return score, token.pos
        if declared:
            return _typed(words[j:j+3], target), token.pos
    return 0, None


def _inspect(root, site, target):
    data, words = _prefix(root, site)
    if not target or len(words) < 2 or words[-1].text != b'.':
        return 0, ''
    expr = words[:-1]
    end = expr[-1]
    if end.text in (b'{}', b'()'):
        start = len(expr)-2
        if start >= 0 and expr[start].text == b'[]':
            start -= 1
        prev = expr[start] if start >= 0 else None
        if prev and prev.text == b'.':  # value.(*Type).Method
            return _typed(end.inner, target, 2), ''
        # Never mistake an argument in f(x).Method for the receiver (x).Method.
        if prev and b'\n' not in data[prev.pos:end.pos] and prev.text not in (
                b'return', b'if', b'for', b'case', b'go', b'defer', b'switch', b'range'):
            if re.fullmatch(_WORD, prev.text):
                if start and expr[start-1].text == b'.':
                    return 0, ''
                return _constructed(expr[start:], target, 2), ''
            if prev.text == b'()':
                return 0, ''
        if end.text == b'{}':
            return 0, ''
        expr = end.inner
        if expr and expr[0].text == b'*':
            expr = expr[1:]
        if len(expr) > 1 and expr[-1].text != b'[]':
            return _constructed(expr, target, 2), ''
    if expr and expr[-1].text == b'[]':
        # Indexing a container says nothing about the element's type.
        return (2 if len(expr) >= 2 and expr[-2].text == target else 0), ''
    if not expr or not re.fullmatch(_WORD, expr[-1].text) or (len(expr) > 1 and expr[-2].text == b'.'):
        return 0, ''
    name = expr[-1].text
    score, pos = _binding(words[:-2], name, target)
    if pos is None and not score and name == target:
        return 2, ''  # method expression T.M(...)
    if pos is None or pos <= data.find(b'\n', words[0].pos) or pos > data.rfind(b'\n'):
        return score, ''
    line = data[data.rfind(b'\n', 0, pos)+1:data.find(b'\n', pos)]
    return score, line.strip().decode(errors='replace')[:120]


def menu(root: Path, t: dict, ids: list[int], limit=None) -> list[int]:
    """Prune typed mismatches only, or fill a fixed budget in evidence order."""
    if not ids or limit == 0:
        return []
    target = _target(root, t)
    scores = {i: _inspect(root, t['Sites'][i], target)[0] for i in ids}
    if limit is None:
        return [i for i in ids if scores[i] >= 0]
    return sorted(sorted(ids, key=lambda i: (-scores[i], i))[:max(0, limit)])


def context(root: Path, t: dict, i: int) -> str:
    """One short receiver declaration, excluding the caller and call lines."""
    return _inspect(root, t['Sites'][i], _target(root, t))[1]
