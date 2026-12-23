#!/usr/bin/env python3
"""Paired local diagnostics for a performance-only change on pinned clean trees.

python3 scripts/bench_pair.py BASE CANDIDATE CORPUS OUTPUT [--pairs 2]
Both executables must be RepoMap. Each corpus directory must already contain
the corresponding bench/search/repos.json revision. No source code is saved.
"""
import argparse
import hashlib
import json
import math
import os
from pathlib import Path
import platform
import statistics
import subprocess
import sys
import tempfile
import time

from bench_search import Mcp, ndcg, rank_of

SUITE = Path(__file__).resolve().parents[1] / "bench/search"
KEYS = "files code_files symbols call_edges file_edges chunks terms communities deferred_fixture_files model".split()


def digest(data):
    return hashlib.sha256(data).hexdigest()


def verify(root, sha):
    def git(*args):
        return subprocess.check_output(["git", "-C", root, *args], text=True).strip()
    if git("rev-parse", "HEAD") != sha or git("status", "--porcelain", "--untracked-files=all", "--ignored"):
        raise ValueError(f"{root} must be clean at {sha}")


def indexed(binary, root, env, warm):
    start = time.perf_counter()
    # wait4 reports this process only. Direct output to a file to avoid pipe deadlocks.
    with tempfile.TemporaryFile() as f:
        with subprocess.Popen([binary, "index", root, "--json"], env=env, stdout=f) as p:
            _, status, usage = os.wait4(p.pid, 0)
            wall = (time.perf_counter() - start) * 1000
            p.returncode = os.waitstatus_to_exitcode(status)
            if p.returncode:
                raise RuntimeError(f"index exited {p.returncode}")
        f.seek(0)
        stats = json.load(f)
    if not stats["files"] or stats["cached" if warm else "parsed"] != stats["files"]:
        raise ValueError(f"unexpected cache state, warm={warm}")
    if stats["model"] != ("" if env["REPOMAP_EMBED"] == "0" else "potion-code-16M-v2"):
        raise ValueError("wrong embedding model or silent fallback, run repomap model first")
    return {k: stats[k] for k in KEYS}, {
        "wall_ms": wall, "rss_mib": usage.ru_maxrss / (2**20 if sys.platform == "darwin" else 1024),
        "cpu_ms": (usage.ru_utime + usage.ru_stime) * 1000,
        **{k: stats[k] for k in ("walk_ms", "parse_ms", "graph_ms")},
    }


def run(binary, root, tasks, cache, repeat, threads, embed):
    env = {k:v for k,v in os.environ.items() if not k.startswith("REPOMAP_")}
    env.update(REPOMAP_CACHE_DIR=cache, RAYON_NUM_THREADS=str(threads), REPOMAP_EMBED=str(int(embed)))
    stats, cold = indexed(binary, root, env, False)
    check, warm = indexed(binary, root, env, True)
    if stats != check:
        raise ValueError("cold and warm graph counts disagree")
    size = sum(f.stat().st_size for f in Path(cache).rglob("*") if f.is_file())
    start = time.perf_counter()
    mcp = Mcp(root, env, binary=binary)
    samples = []
    try:
        mcp.search("configuration file")
        first = (time.perf_counter() - start) * 1000
        for _ in range(repeat):
            for t in tasks:
                ms, hits = mcp.search(t["query"])
                targets = t["relevant"] + t.get("secondary", [])
                ranks = [r for g in targets if (r := rank_of(hits, g)) is not None]
                if not targets or len(hits) > 10:
                    raise ValueError("invalid benchmark question or result length")
                samples.append({"query": t["query"], "ms": ms, "ndcg10": ndcg(ranks, len(targets)),
                                "sha256": digest(json.dumps(hits, sort_keys=True).encode())})
    finally:
        mcp.close()
    if mcp.p.returncode:
        raise RuntimeError("MCP exited with failure")
    return dict(stats=stats, populate=cold, warm=warm, bytes=size, mcp_first_ms=first, search=samples)


def summarize(rows):
    ref = rows[0]
    for row in rows:
        if row["stats"] != ref["stats"] or len(row["search"]) != len(ref["search"]):
            raise ValueError("coverage mismatch")
    result = {}
    for side in ("base", "candidate"):
        group = [r for r in rows if r["side"] == side]
        queries = [q for row in group for q in row["search"]]
        times = sorted(q["ms"] for q in queries)
        result[side] = {
            "samples": len(times), "p50_ms": statistics.median(times), "p95_ms": times[math.ceil(len(times)*.95)-1],
            "ndcg10": statistics.mean(q["ndcg10"] for q in queries),
            "first_ms": statistics.median(r["mcp_first_ms"] for r in group),
            **{f"{p}_{k}": statistics.median(r[p][k] for r in group)
               for p in ("populate", "warm") for k in ("wall_ms", "cpu_ms", "rss_mib")},
        }
    result["changed_answers"] = sorted({q["query"] for row in rows for q, old in zip(row["search"], ref["search"])
                                        if (q["query"], q["sha256"]) != (old["query"], old["sha256"])})
    return result


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    for arg in ("base", "candidate", "corpus", "output"):
        ap.add_argument(arg, type=Path)
    ap.add_argument("--suite", type=Path, default=SUITE)
    ap.add_argument("--pairs", type=int, default=2)
    ap.add_argument("--repeat", type=int, default=2)
    ap.add_argument("--threads", type=int, default=4)
    ap.add_argument("--keywords", action="store_true")
    ap.add_argument("--repo", action="append")
    args = ap.parse_args()
    if sys.platform not in ("linux", "darwin") or min(args.pairs, args.repeat, args.threads) < 1:
        ap.error("requires Linux or macOS and positive counts")
    binaries = {name: getattr(args, name).resolve() for name in ("base", "candidate")}
    results = dict(platform=platform.platform(), cpus=os.cpu_count(), threads=args.threads,
                   pairs=args.pairs, repeat=args.repeat, hybrid=not args.keywords,
                   binaries={k:digest(v.read_bytes()) for k,v in binaries.items()}, repos={})
    specs = json.loads((args.suite / "repos.json").read_text())
    if args.repo and set(args.repo) - {s["name"] for s in specs}:
        ap.error("unknown repo")
    for spec in specs:
        name = spec["name"]
        if args.repo and name not in args.repo:
            continue
        root = (args.corpus / name).resolve()
        verify(root, spec["revision"])
        raw = (args.suite / "annotations" / (name+".json")).read_bytes()
        tasks = json.loads(raw)
        rows = []
        for i in range(args.pairs):
            for side in (list(binaries) if i % 2 == 0 else list(reversed(binaries))):
                with tempfile.TemporaryDirectory() as cache:
                    row = run(binaries[side], root / (spec.get("benchmark_root") or "."), tasks, cache, args.repeat, args.threads, not args.keywords)
                    rows.append(dict(side=side, pair=i, **row))
                    print(name, i, side, round(row["populate"]["wall_ms"]), flush=True)
        verify(root, spec["revision"])
        results["repos"][name] = dict(revision=spec["revision"], annotations=digest(raw), rows=rows)
    for name, repo in results["repos"].items():
        repo["summary"] = summarize(repo["rows"])
        print(name, repo["summary"], flush=True)
    args.output.write_text(json.dumps(results, indent=2)+"\n")
    if any(r["summary"]["changed_answers"] for r in results["repos"].values()):
        raise SystemExit("search responses changed, inspect raw results")


if __name__ == "__main__":
    main()
