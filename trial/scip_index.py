"""Offline SCIP baseline. The CLIs do static analysis; ranking is ours.

A document gets one vote per distinct matching query term, not per mention.
We use the spelling at a SCIP occurrence (so locals/aliases work), and the
file stem for a synthetic module definition. Keep identifiers and their
snake/camel parts. A whole identifier and a non-module definition each double
the vote; weight by smoothed IDF over all indexed documents. Rank descending,
then lexicographically by POSIX path. There is no source text fallback.
"""

import json
import math
import re
import shutil
import subprocess
import sys
from collections import defaultdict
from pathlib import Path
from tempfile import TemporaryDirectory
from typing import NamedTuple

from google.protobuf import descriptor_pb2, message_factory


_TOOLS = {"scip-python": "0.6.8", "scip-typescript": "0.6.2"}
_JS = {".ts", ".tsx", ".js", ".jsx"}


def _index_type():
    # Wire projection of https://github.com/scip-code/scip/blob/main/scip.proto
    # for the pinned producers. Unknown fields (e.g. documentation) are ignored.
    schema = descriptor_pb2.FileDescriptorProto(name="projection.proto", syntax="proto3")
    field = descriptor_pb2.FieldDescriptorProto
    for name, fields in {
        "ToolInfo": [(1, "name", str), (2, "version", str)],
        "Metadata": [(2, "tool_info", "ToolInfo")],
        "Occurrence": [(1, "range", int), (2, "symbol", str), (3, "symbol_roles", int)],
        "Document": [(1, "relative_path", str), (2, "occurrences", "Occurrence")],
        "Index": [(1, "metadata", "Metadata"), (2, "documents", "Document")],
    }.items():
        message = schema.message_type.add(name=name)
        for number, key, kind in fields:
            item = message.field.add(name=key, number=number)
            if key in {"range", "occurrences", "documents"}:
                item.label = field.LABEL_REPEATED
            if kind is str:
                item.type = field.TYPE_STRING
            elif kind is int:
                item.type = field.TYPE_INT32
            else:
                item.type = field.TYPE_MESSAGE
                item.type_name = kind
    return message_factory.GetMessages([schema])["Index"]


_Index = _index_type()
_CAMEL = re.compile(r"(?<=[a-z0-9])(?=[A-Z])|(?<=[A-Z])(?=[A-Z][a-z])")


def _terms(text: str) -> set[str]:
    terms = set()
    for word in re.findall(r"\w+", text):
        terms.add(word.casefold())
        terms.update(_CAMEL.sub("_", word).casefold().split("_"))
    terms.discard("")
    return terms


class _Hit(NamedTuple):
    weight: int
    line: int
    name: str
    role: str


def _document(source: Path, occurrences) -> dict[str, _Hit]:
    # Both CLIs count UTF-16 code units, not Python code points. Restrict
    # lexical evidence to single-line occurrences with an actual SCIP symbol.
    text = source.read_text(encoding="utf-8-sig", errors="replace")
    lines = [line.encode("utf-16-le") for line in text.split("\n")]
    best = {}
    for occ in occurrences:
        if not occ.symbol:
            continue
        pos = occ.range
        if len(pos) not in (3, 4) or min(pos) < 0:
            raise ValueError(f"Invalid SCIP range in {source.name}")
        line, start, end = pos[0], pos[1], pos[-1]
        if len(pos) == 4 and pos[2] != line:
            continue
        role = "def" if occ.symbol_roles & 1 else "ref"
        if role == "def" and line == start == end == 0:
            role, name = "module", source.stem
        else:
            span = lines[line][2 * start : 2 * end]
            name = span.decode("utf-16-le", "replace").strip()
        whole = name.casefold()
        for term in _terms(name):
            weight = (2 if role == "def" else 1) * (2 if term == whole else 1)
            hit = _Hit(weight, line + 1, name, role)
            old = best.get(term)
            if old is None or (-weight, role, hit.line, name) < (
                -old.weight, old.role, old.line, old.name
            ):
                best[term] = hit
    return best


def _executable(name: str) -> Path:
    found = shutil.which(name)
    if not found or not Path(found).is_absolute():
        raise RuntimeError(f"Install {name} on an absolute, trusted PATH")
    return Path(found).resolve(strict=True)


def _index(root: Path, tool: str, paths: list[str]) -> dict[str, dict[str, _Hit]]:
    with TemporaryDirectory(prefix="scip-") as temp:
        work = Path(temp)
        src = work / "src"
        for path in paths:
            target = src / path
            target.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(root / path, target)

        # No source configs, plugins, manifests, environments, or dependency
        # installs. Pyright still probes python -c; keep cwd off sys.path and
        # expose just the trusted interpreter on the subprocess PATH.
        bin_dir = work / "bin"
        bin_dir.mkdir()
        output = work / "index.scip"
        cmd = [_executable("node"), _executable(tool), "index", "--output", output]
        if tool == "scip-python":
            for name in ("python3", "python"):
                (bin_dir / name).symlink_to(sys.executable)
            env_file = work / "environment.json"
            env_file.write_text("[]")
            # Explicit, non-source exclude overrides Pyright's hidden-dir defaults.
            (src / "pyrightconfig.json").write_text(json.dumps({
                "include": ["."], "exclude": ["pyrightconfig.json"],
            }))
            cmd += ["--project-name=workspace", "--project-version=0", "--environment", env_file]
        else:
            (src / "tsconfig.json").write_text(json.dumps({
                "compilerOptions": {
                    "allowJs": True, "jsx": "preserve", "noEmit": True, "types": [],
                    "module": "esnext", "moduleResolution": "bundler",
                },
                "files": paths,
            }))
            cmd += ["--no-progress-bar", "--max-file-byte-size", "1gb"]
        result = subprocess.run(
            cmd, cwd=src, stdin=subprocess.DEVNULL, capture_output=True,
            env={"PATH": str(bin_dir), "HOME": temp, "PYTHONSAFEPATH": "1",
                 "PYTHONNOUSERSITE": "1", "PYTHONDONTWRITEBYTECODE": "1"},
        )
        # Upstream may report exceptions yet return zero and emit partial data.
        log = result.stdout + result.stderr
        if (result.returncode or b"unexpected error indexing project root" in log
                or b"Cancelling analysis" in log):
            raise RuntimeError(f"{tool} indexing failed (exit {result.returncode})")

        # Each CLI appends serialized Index fragments. Protobuf merges them,
        # retaining *all* repeated documents, not just the first/last fragment.
        index = _Index.FromString(output.read_bytes())
        info = index.metadata.tool_info
        if (info.name, info.version) != (tool, _TOOLS[tool]):
            raise ValueError(f"Expected SCIP output from {tool}@{_TOOLS[tool]}")
        documents = {doc.relative_path: doc for doc in index.documents}
        if len(documents) != len(index.documents) or documents.keys() != set(paths):
            raise ValueError(f"{tool} emitted duplicate, missing, or unexpected documents")
        return {path: _document(src / path, documents[path].occurrences) for path in paths}


def _sources(directory: Path):
    for entry in sorted(directory.iterdir()):
        if entry.is_symlink():
            raise ValueError("SCIP requires a symlink-free source projection")
        if entry.is_dir():
            yield from _sources(entry)
        elif entry.is_file() and (entry.suffix in _JS or entry.suffix == ".py"):
            yield entry


class Adapter:
    """One lazy, persistent index per repository. Changes are never inferred."""

    def __init__(self, root: Path):
        if root.is_symlink():
            raise ValueError("Symlinked SCIP root")
        self.root = root.resolve(strict=True)
        self.scale = root.name == "scale"
        self._groups = None

    def _group(self, relative: Path) -> tuple[str, str]:
        if relative.suffix == ".py":
            tool = "scip-python"
        elif relative.suffix in _JS:
            tool = "scip-typescript"
        else:
            raise ValueError("Not a supported SCIP source file")
        # Only the independently generated scale packages have no cross-imports.
        package = relative.parts[0] if self.scale and len(relative.parts) > 1 else ""
        return tool, package

    def _refresh(self, changed: str | None):
        affected = None
        relative = None
        if changed is not None:
            relative = (self.root / changed).relative_to(self.root)
            if ".." in relative.parts:
                raise ValueError("Changed file outside SCIP root")
            affected = self._group(relative)
        if self._groups is not None and affected is None:
            return
        only = affected if self._groups is not None else None
        base = self.root / only[1] if only else self.root
        if base.is_symlink():
            raise ValueError("Symlinked SCIP package")
        files = defaultdict(list)
        for path in _sources(base):
            rel = path.relative_to(self.root)
            group = self._group(rel)
            if not only or group == only:
                files[group].append(rel.as_posix())
        if relative is not None and relative.as_posix() not in files[affected]:
            raise FileNotFoundError(changed)
        fresh = {key: _index(self.root, key[0], paths) for key, paths in files.items()}
        self._groups = {**(self._groups or {}), **fresh}

    def query(self, query: str, changed: str | None) -> tuple[list[str], str]:
        try:
            self._refresh(changed)
        except Exception:
            self._groups = None  # never serve stale results after an indexing failure
            raise
        docs = {p: d for group in self._groups.values() for p, d in group.items()}
        scores = defaultdict(float)
        evidence = {}
        for term in sorted(_terms(query)):
            hits = [(path, doc[term]) for path, doc in docs.items() if term in doc]
            idf = 1 + math.log((1 + len(docs)) / (1 + len(hits)))
            for path, hit in hits:
                vote = idf * hit.weight
                scores[path] += vote
                key = (-vote, hit.role, hit.line, hit.name)
                evidence[path] = min(key, evidence.get(path, key))
        paths = sorted(scores, key=lambda p: (-scores[p], p))[:10]
        lines = []
        for path in paths:
            _, role, line, symbol = evidence[path]
            lines.append(f"{path}:{line}\t{role}\t{symbol}")
        return paths, "\n".join(lines)
