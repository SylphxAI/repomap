"""Offline ripgrep + tree-sitter file search. One complete evidence line per hit."""

import math
import os
import re
import subprocess
from collections import Counter, defaultdict
from dataclasses import dataclass, field
from functools import lru_cache
from pathlib import Path

import tree_sitter_javascript as js
import tree_sitter_python as py
import tree_sitter_typescript as ts
from tree_sitter import Language, Parser, Query, QueryCursor

_PYTHON = """
(function_definition name: (identifier) @name)
(class_definition name: (identifier) @name)
(module (expression_statement (assignment left: (identifier) @name)))
"""
_ECMA = """
(class_declaration name: (_) @name)
(function_declaration name: (_) @name)
(generator_function_declaration name: (_) @name)
(method_definition name: (_) @name)
(program (_ (variable_declarator name: (identifier) @name)))
(export_statement declaration: (_ (variable_declarator name: (identifier) @name)))
(variable_declarator name: (identifier) @name value: [(arrow_function) (function_expression)])
(pair key: (property_identifier) @name value: [(arrow_function) (function_expression)])
"""
_JAVASCRIPT = _ECMA + "(field_definition property: (_) @name)"
_TYPESCRIPT = (
    _ECMA
    + """
(abstract_class_declaration name: (_) @name)
(interface_declaration name: (_) @name)
(type_alias_declaration name: (_) @name)
(enum_declaration name: (_) @name)
(public_field_definition name: (_) @name)
(method_signature name: (_) @name)
(function_signature name: (_) @name)
(abstract_method_signature name: (_) @name)
"""
)

_WORD = re.compile(r"[^\W_]+(?:_[^\W_]+)*")
_BOUNDARY = re.compile(r"_+|(?<=[a-z0-9])(?=[A-Z])|(?<=[A-Z])(?=[A-Z][a-z])")


@lru_cache(maxsize=16384)
def _parts(name: str) -> tuple[str, ...]:
    return (name.lower(), *(part.lower() for part in _BOUNDARY.split(name)))


def _terms(text: str) -> set[str]:
    """Keep whole identifiers as well as their snake_case and HTTPServer parts."""
    return {term for name in _WORD.findall(text) for term in _parts(name)}


_STOP = _terms(
    "a an and are as at be by do does for from how i in is it of on or that the "
    "this to what when where which with"
)


def _grammar(language, patterns: str):
    lang = Language(language())
    return Parser(lang), Query(lang, patterns)


@dataclass
class _Hit:
    lines: Counter[str] = field(default_factory=Counter)
    defined: set[str] = field(default_factory=set)
    quality: int = 0
    evidence: str = ""


class Adapter:
    def __init__(self, root: Path):
        self.root = root
        javascript = _grammar(js.language, _JAVASCRIPT)
        self.grammars = {
            "py": _grammar(py.language, _PYTHON),
            "js": javascript,
            "jsx": javascript,
            "ts": _grammar(ts.language_typescript, _TYPESCRIPT),
            "tsx": _grammar(ts.language_tsx, _TYPESCRIPT),
        }
        self.definitions: dict[str, dict[int, set[str]]] = {}

    def _definitions(self, path: str) -> dict[int, set[str]]:
        # Parse lazily and retain only name terms by one-based source line, not trees.
        if path not in self.definitions:
            parser, query = self.grammars[path.rsplit(".", 1)[1]]
            tree = parser.parse((self.root / path).read_bytes())
            names = defaultdict(set)
            for node in QueryCursor(query).captures(tree.root_node).get("name", []):
                names[node.start_point.row + 1].update(
                    _terms(node.text.decode(errors="replace"))
                )
            self.definitions[path] = names
        return self.definitions[path]

    def _matches(self, terms: set[str]):
        # Literal OR, not a user-supplied regex. NUL separates paths from numbered
        # lines, so colons, spaces and even newlines in filenames are unambiguous.
        glob = "*.{" + ",".join(self.grammars) + "}"
        rg = ["rg", "--no-config", "--no-ignore", "--hidden", "-g", glob, "-g", "!.git"]
        result = subprocess.run(
            [*rg, "--color=never", "--no-heading", "-aHn0iF", "-f", "-", "."],
            cwd=self.root,
            input="\n".join(sorted(terms)).encode(),
            stdout=subprocess.PIPE,
            check=False,
        )
        if result.returncode != 1:  # 1 is ripgrep's normal no-match status
            result.check_returncode()
        for match in re.finditer(rb"([^\0]+)\0(\d+):([^\n]*)\n", result.stdout):
            path, number, text = match.groups()
            path = os.fsdecode(path).removeprefix("./")
            yield path, int(number), text.rstrip(b"\r").decode(errors="replace")

    def query(self, query: str, changed: str | None = None) -> tuple[list[str], str]:
        if changed is not None:
            self.definitions.pop(str(Path(changed)), None)
        terms = _terms(query)
        if not terms:
            return [], ""
        terms = terms - _STOP or terms
        hits = defaultdict(_Hit)
        for path, number, text in self._matches(terms):
            # Refine substring candidates to whole words or identifier components.
            matched = terms & _terms(text)
            if not matched:
                continue
            defined = matched.intersection(self._definitions(path).get(number, ()))
            hit = hits[path]
            hit.lines.update(matched)
            hit.defined.update(defined)
            quality = len(matched) + 2 * len(defined)
            if quality > hit.quality:
                hit.quality = quality
                hit.evidence = f"{path}:{number}:{text}"

        # Smoothed inverse file frequency over candidates. Saturate line frequency
        # below 2 so repeated references alone cannot outvote a declaration.
        df = Counter(term for hit in hits.values() for term in hit.lines)
        idf = {t: 1 + math.log((1 + len(hits)) / (1 + n)) for t, n in df.items()}

        def rank(path: str):
            hit = hits[path]
            location = _terms(path)
            score = math.fsum(
                idf[t] * (2 * n / (1 + n) + 2 * (t in hit.defined) + (t in location))
                for t, n in hit.lines.items()
            )
            return -score, -hit.quality, path

        paths = sorted(hits, key=rank)[:10]
        return paths, "\n".join(hits[path].evidence for path in paths)
