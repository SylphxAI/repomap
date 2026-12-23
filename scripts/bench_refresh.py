#!/usr/bin/env python3
"""Measure time to *correct* answers after edits with independent MCP readers.

Pass a small, immutable source-only tree. All writes go to a temporary copy.
Each worker has a separate MCP process and all share a single facts cache.
"""
import argparse
import concurrent.futures
import json
import os
from pathlib import Path
import shutil
import tempfile
import time

from bench_pair import digest, indexed
from bench_search import Mcp

PROBE = "repomap_freshness_probe.ts"


def probe(binary, source, count, edits, threads):
    with tempfile.TemporaryDirectory() as tmp, concurrent.futures.ThreadPoolExecutor(count) as workers:
        root = Path(tmp) / "tree"
        shutil.copytree(source, root, symlinks=True)
        file = root / PROBE
        if file.is_symlink() or file.exists():
            raise ValueError("probe name already exists")

        def update(i):
            name = f"repomapFreshnessProbe{i:03d}"
            file.write_text(f"export function {name}() {{ return '{i:03d}' }}\n")
            return name

        env = {k:v for k,v in os.environ.items() if not k.startswith("REPOMAP_")}
        env.update(REPOMAP_CACHE_DIR=str(Path(tmp)/"cache"), REPOMAP_EMBED="1", RAYON_NUM_THREADS=str(threads))
        current = update(0)
        stats, _ = indexed(binary, root, env, False)
        procs = []
        samples = []

        def found(proc, name):
            _, hits = proc.search(name)
            return bool(hits and hits[0]["file"] == PROBE and (hits[0].get("symbol") or {}).get("name") == name)

        def wait_for(proc):
            polls = 0
            while time.perf_counter() - start < 30:
                polls += 1
                if found(proc, current):
                    return {"ms": 1000*(time.perf_counter()-start), "polls":polls}
                time.sleep(.05)
            raise RuntimeError(f"symbol {current} never reached rank one")

        try:
            start = time.perf_counter()
            procs = list(workers.map(lambda _: Mcp(root, env, binary=binary), range(count)))
            first = list(workers.map(wait_for, procs))
            for i in range(1, edits+1):
                prior, current = current, update(i)
                start = time.perf_counter()
                sample = list(workers.map(wait_for, procs))
                if any(found(p, prior) for p in procs):
                    raise RuntimeError("stale symbol still ranks first")
                samples.append(sample)
        finally:
            for p in procs:
                p.close()
        check, _ = indexed(binary, root, env, True)
        if stats != check:
            raise RuntimeError("changed coverage")
        return dict(readers=count, stats=stats, first=first, refresh=samples)


if __name__ == "__main__":
    ap = argparse.ArgumentParser(description=__doc__)
    for arg in ("base","candidate","tree","out"):
        ap.add_argument(arg,type=Path)
    ap.add_argument("--edits",type=int,default=3)
    args = ap.parse_args()
    if not 1 <= args.edits <= 999:
        ap.error("edits must be between 1 and 999")
    data = []
    for count in (1,4):
        for side in (("base","candidate") if count==1 else ("candidate","base")):
            binary = getattr(args,side).resolve(strict=True)
            result = probe(binary,args.tree,count,args.edits,2)
            data.append(dict(side=side,binary=digest(binary.read_bytes()),threads_per_reader=2,**result))
            print(side,count,[round(max(p["ms"] for p in edit)) for edit in result["refresh"]],flush=True)
    args.out.write_text(json.dumps(data,indent=2)+"\n")
