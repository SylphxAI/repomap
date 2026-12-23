#!/usr/bin/env python3
"""Offline direct CALLS regression fixtures. Print one JSON report on success."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile

# One declaration per line. Leaf modules have no outgoing edges. The two
# clients use equivalent constructs where the three languages allow them.
LEAVES = {
    "red": ["Read", "Decode", "Store", "Label"],
    "blue": ["Decode", "Flush", "Unused"],
    "green": ["Decode", "Convert"],
}
# Closed world. All other caller -> leaf pairs, including the shadow and
# function-value controls, are explicitly negative. Repeated calls count once.
TRUTH = {
    "app": {
        "Direct": ["red.Read"],
        "Combo": ["red.Read", "blue.Flush"],
        "RedPath": ["red.Decode"],
        "BluePath": ["blue.Decode"],
        "Both": ["red.Decode", "blue.Decode"],
        "Renamed": ["red.Store"],
        "Twice": ["blue.Flush"],
        "OnlyRef": [],
        "Transitive": [],
        "Shadow": [],
    },
    "solo": {
        "SingleImport": ["blue.Decode"],
        "OtherClient": ["blue.Flush"],
    },
}
CLIENTS = {
    "python": {
        "app": """from red import Read, Store as Convert, Label
import red
import blue as b

def Direct(): return Read()
def Combo(): return Read() + b.Flush()
def RedPath(): return red.Decode()
def BluePath(): return b.Decode()
def Both(): return red.Decode() + b.Decode()
def Renamed(): return Convert()
def Twice(): return b.Flush() + b.Flush()
def OnlyRef(): return Label
def Transitive(): return Direct()
def Shadow(Read): return Read()
""",
        "solo": """from blue import Decode, Flush

def SingleImport(): return Decode()
def OtherClient(): return Flush()
""",
    },
    "typescript": {
        "app": """import { Read, Store as Convert, Label } from "./red"
import * as red from "./red"
import * as b from "./blue"

export function Direct() { return Read() }
export function Combo() { return Read() + b.Flush() }
export function RedPath() { return red.Decode() }
export function BluePath() { return b.Decode() }
export function Both() { return red.Decode() + b.Decode() }
export function Renamed() { return Convert() }
export function Twice() { return b.Flush() + b.Flush() }
export function OnlyRef() { return Label }
export function Transitive() { return Direct() }
export function Shadow(Read: () => number) { return Read() }
""",
        "solo": """import { Decode, Flush } from "./blue"

export function SingleImport() { return Decode() }
export function OtherClient() { return Flush() }
""",
    },
    "go": {
        "app": """package client

import (
    "example.org/callers/red"
    b "example.org/callers/blue"
)

func Direct() int { return red.Read() }
func Combo() int { return red.Read() + b.Flush() }
func RedPath() int { return red.Decode() }
func BluePath() int { return b.Decode() }
func Both() int { return red.Decode() + b.Decode() }
func Renamed() int { Convert := red.Store; return Convert() }
func Twice() int { return b.Flush() + b.Flush() }
func OnlyRef() func() int { return red.Label }
func Transitive() int { return Direct() }
func Shadow(Read func() int) int { return Read() }
""",
        "solo": """package client

import "example.org/callers/blue"

func SingleImport() int { return blue.Decode() }
func OtherClient() int { return blue.Flush() }
""",
    },
}

LIMIT = 128


def require(condition, message):
    if not condition:
        raise ValueError(message)


def fixture(language):
    files, leaves, callers = {}, {}, {}
    ext = {"python": "py", "typescript": "ts", "go": "go"}[language]
    if language == "go":
        files["go.mod"] = "module example.org/callers\n\ngo 1.21\n"
    for module, names in LEAVES.items():
        path = f"{module}/{module}.go" if language == "go" else f"{module}.{ext}"
        lines = [f"package {module}", ""] if language == "go" else []
        for name in names:
            lines.append({
                "python": f"def {name}(): return 1",
                "typescript": f"export function {name}() {{ return 1 }}",
                "go": f"func {name}() int {{ return 1 }}",
            }[language])
            leaves[f"{module}.{name}"] = (path, len(lines), name)
        files[path] = "\n".join(lines) + "\n"
    for module, source in CLIENTS[language].items():
        path = f"{module}.{ext}"
        files[path] = source
        for line, text in enumerate(source.splitlines(), 1):
            match = re.match(r"(?:def|func|export function) (\w+)\(", text)
            if match:
                name = match[1]
                callers[(path, line, name)] = f"{module}.{name}"
    expected = {f"{m}.{n}" for m, funcs in TRUTH.items() for n in funcs}
    require(len(callers) == len(expected) and set(callers.values()) == expected, "caller manifest mismatch")
    gold = {(f"{m}.{n}", target) for m, funcs in TRUTH.items() for n, targets in funcs.items() for target in targets}
    require(all(t in leaves for _, t in gold), "missing target declaration")
    require((len(leaves), len(callers), len(gold)) == (9, 12, 11), "unexpected fixture size")
    return files, leaves, callers, gold


def identity(symbol):
    require(type(symbol["line"]) is int, "invalid symbol line")
    return symbol["file"], symbol["line"], symbol["name"]


def read_edges(result, target, key, callers):
    require(result["deferred_files"] == 0 and identity(result["symbol"]) == key, f"wrong target for {key}")
    sites = result["callers"]
    require(isinstance(sites, list) and len(sites) < LIMIT, "malformed or potentially truncated callers")
    edges = set()
    for site in sites:
        source = identity(site["symbol"])
        require(site["via"] == "call" and source in callers and site["at"] == source[1], f"bad site {site}")
        edges.add((callers[source], target))
    return edges


def measure(binary, language, scratch):
    files, leaves, callers, gold = fixture(language)
    root = scratch / language
    for path, source in files.items():
        dest = root / path
        dest.parent.mkdir(parents=True, exist_ok=True)
        dest.write_text(source, encoding="utf-8")
    env = dict(os.environ, REPOMAP_EMBED="0", REPOMAP_CACHE_DIR=str(scratch / "cache" / language))
    predicted = set()
    for target, key in leaves.items():
        address = f"{key[0]}:{key[1]}"
        out = subprocess.check_output(
            [binary, "context", address, "--json", "--limit", str(LIMIT), "-C", str(root)],
            env=env, timeout=30, cwd=root,
        )
        predicted.update(read_edges(json.loads(out), target, key, callers))
    return gold, predicted, len(callers) * len(leaves)


def score(gold, predicted, pairs):
    tp, fp, fn = len(gold & predicted), len(predicted - gold), len(gold - predicted)
    return {
        "tp": tp, "fp": fp, "fn": fn, "tn": pairs - len(gold | predicted),
        "precision": tp / len(predicted) if predicted else None,
        "recall": tp / len(gold), "f1": 2 * tp / (len(gold) + len(predicted)),
        "false_positives": sorted(predicted - gold), "false_negatives": sorted(gold - predicted),
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    binary = parser.parse_args().binary.resolve(strict=True)
    report = {
        "suite": "callers-v1",
        "harness_sha256": hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
        "binary_sha256": hashlib.sha256(binary.read_bytes()).hexdigest(),
        "languages": {},
    }
    all_gold, all_predictions, pairs = set(), set(), 0
    with tempfile.TemporaryDirectory() as d:
        for language in CLIENTS:
            gold, predicted, n = measure(binary, language, Path(d).resolve())
            report["languages"][language] = score(gold, predicted, n)
            all_gold.update((language, *edge) for edge in gold)
            all_predictions.update((language, *edge) for edge in predicted)
            pairs += n
    report["micro"] = score(all_gold, all_predictions, pairs)
    print(json.dumps(report, indent=2))


if __name__ == "__main__":
    main()
