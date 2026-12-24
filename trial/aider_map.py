"""One offline aider-chat RepoMap session. Run from outside the source tree."""

import re
import sys
from collections import Counter
from contextlib import redirect_stdout
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch

import tiktoken
from aider.io import InputOutput
from aider.repomap import RepoMap, get_scm_fname
from grep_ast import filename_to_lang
from grep_ast.tsl import get_language, get_parser
from tree_sitter import Query


EXTENSIONS = {".py", ".js", ".ts", ".tsx", ".jsx"}
ENCODING = "cl100k_base"


def prepare():
    """Image build only: populate TIKTOKEN_CACHE_DIR and check bundled grammars."""
    tiktoken.get_encoding(ENCODING)
    for suffix in sorted(EXTENSIONS):
        lang = filename_to_lang("file" + suffix)
        get_parser(lang)
        Query(get_language(lang), get_scm_fname(lang).read_text())


class _TokenCounter:
    def __init__(self):
        # Fail closed even if tiktoken rejects a corrupt cache entry and retries.
        with patch("tiktoken.load.read_file", side_effect=RuntimeError("Run --prepare first")):
            self.encoding = tiktoken.get_encoding(ENCODING)

    def token_count(self, text):
        return len(self.encoding.encode_ordinary(text))


def _mentions(query, paths):
    # Coder.get_ident_mentions, get_file_mentions and get_ident_filename_matches
    # with no files in chat. Avoid importing the chat, Git and LLM machinery.
    idents = set(re.split(r"\W+", query))
    stems = {word.lower() for word in idents if len(word) >= 5}
    words = {word.rstrip(",.!;:?").strip("\"'`*_") for word in query.split()}
    normalized = {word.replace("\\", "/") for word in words}
    counts = Counter(path.name for path in paths.values())
    files = {
        rel for rel, path in paths.items()
        if rel.replace("\\", "/") in normalized
        or (counts[path.name] == 1 and path.name in words)
        or path.stem.lower() in stems
    }
    return idents, files


class Adapter:
    def __init__(self, root: Path):
        self.root = root.resolve(strict=True)
        if Path.cwd().is_relative_to(self.root):
            raise ValueError("Run the adapter outside the corpus")
        self.paths = {
            path.relative_to(self.root).as_posix(): path
            for path in self.root.rglob("*")
            if path.suffix in EXTENSIONS and not path.is_symlink() and path.is_file()
        }
        # Retain upstream diskcache, never read a corpus-supplied pickle or write into it.
        self.cache = TemporaryDirectory(prefix="aider-tags-")

        class SessionMap(RepoMap):
            TAGS_CACHE_DIR = self.cache.name

        with redirect_stdout(sys.stderr):
            self.repo_map = SessionMap(
                root=str(self.root), io=InputOutput(pretty=False, fancy_input=False),
                main_model=_TokenCounter(), map_tokens=1600, map_mul_no_files=1,
            )

    def query(self, query: str, changed: str | None = None) -> tuple[list[str], str]:
        repo = self.repo_map
        if changed is not None:
            path = self.root / changed
            if path.resolve() != path or not path.is_relative_to(self.root):
                raise ValueError("Invalid changed path")
            rel = path.relative_to(self.root).as_posix()
            if path.suffix in EXTENSIONS and path.is_file():
                self.paths[rel] = path
            else:
                self.paths.pop(rel, None)
            # force_refresh bypasses only the last map, not mtime-based tag/tree caches.
            repo.TAGS_CACHE.pop(str(path), None)
            repo.tree_context_cache.pop(rel, None)
            repo.map_cache.clear()

        idents, files = _mentions(query, self.paths)
        with redirect_stdout(sys.stderr):
            response = repo.get_repo_map(
                chat_files=set(), other_files={str(path) for path in self.paths.values()},
                mentioned_idents=idents, mentioned_fnames=files, force_refresh=changed is not None,
            ) or ""
        # RepoMap.to_tree emits both bare paths and path: headers in display order.
        headers = (line.removesuffix(":") for line in response.splitlines())
        return [name for name in headers if name in self.paths], response


if __name__ == "__main__":
    if sys.argv[1:] != ["--prepare"]:
        raise SystemExit("usage: aider_map.py --prepare")
    prepare()
