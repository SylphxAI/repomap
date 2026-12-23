"""End-to-end synthetic scale diagnostic with mixed MCP searches. No quality claim."""

import hashlib
import json
import os
import platform
import statistics
import subprocess
import sys
import tempfile
import time
from pathlib import Path

from bench_search import Mcp

ACTIONS = "forward store parse resolve update evaluate create purge rotate load".split()
OBJECTS = "request policy order account packet record cart cookie ledger message".split()
KINDS = ("identifier", "words", "description")


def name(i):
    return f"{ACTIONS[i % 10]}_{OBJECTS[i // 10 % 10]}_{i}"


def measure(binary, output, root):
    data = dict(binary=hashlib.sha256(binary.read_bytes()).hexdigest(), host=platform.platform(),
                rayon_threads=4, complete=False, rows=[])
    src = root / "src"
    src.mkdir()
    env = {k: v for k, v in os.environ.items() if not k.startswith("REPOMAP_")}
    env.update(REPOMAP_CACHE_DIR=str(root / "cache"), RAYON_NUM_THREADS="4", REPOMAP_EMBED="1")
    start = time.perf_counter()
    for j in range(500):
        group = src / f"shard{j:04}"
        group.mkdir()
        for i in range(1000 * j, 1000 * (j + 1)):
            (group / f"handler{i}.py").write_text(f"def {name(i)}(value):\n    return value + {i}\n")
    data["generation_s"] = time.perf_counter() - start
    start = time.perf_counter()
    index = json.loads(subprocess.check_output([binary, "index", src, "--json"], env=env, timeout=900))
    data["build_s"] = time.perf_counter() - start
    data["index"] = {k: v for k, v in index.items() if k != "root"}
    if index["files"] != 500000 or index["symbols"] != 500000 or index["model"] != "potion-code-16M-v2":
        raise ValueError("unexpected corpus size or model")
    for turn, arm in enumerate(["bucket","bitmap","bitmap","bucket"]):
        if arm=="bucket":env["REPOMAP_COMPARE_BUCKETS"]="1"
        else:env.pop("REPOMAP_COMPARE_BUCKETS",None)
        client = Mcp(src, env, binary)
        try:
            client.search("evaluate request")
            for j in range(144):
                i = (j * 97181 + 498617) % 500000
                query = [name(i), name(i).replace("_", " "),
                         f"where to {ACTIONS[i % 10]} the {OBJECTS[i // 10 % 10]} value"][j % 3]
                ms, hits = client.search(query)
                if not hits:
                    raise ValueError(f"empty result for {query}")
                data["rows"].append(dict(digest=hashlib.sha256(json.dumps(hits,sort_keys=True).encode()).hexdigest(),arm=arm,turn=turn,query=query, kind=KINDS[j % 3], ms=ms, top=hits[0]["file"]))
    
        finally:
            client.close()
        output.write_text(json.dumps(data,indent=2))
    data["complete"] = True
    data["median"] = statistics.median(x["ms"] for x in data["rows"])
    output.write_text(json.dumps(data, indent=2))
    print("500k mixed MCP median (ms)", data["median"])


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as folder:
        measure(Path(sys.argv[1]).resolve(), Path(sys.argv[2]), Path(folder))
