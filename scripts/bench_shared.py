#!/usr/bin/env python3
"""Paired same-repo memory and latency diagnostic for macOS and Linux.

python3 scripts/bench_shared.py BINARY CORPUS OUTPUT --repo rust-analyzer --readers 1 4 8 --pairs 2

Populate a single facts cache, then start fresh servers for each group. Compare
N independent stdio servers with N stdio bridges and one shared server. Each
reader submits the complete pinned query list in a different cyclic order.
By default each engine has its own --threads Rayon budget. With --equal-workers
the shared engine gets N times that budget, matching the N independent pools.
OS thread counts and helper threads can still differ. RSS is sampled after all
replies. Summed RSS can count shared pages more than once. Linux PSS apportions
them across processes. The controller is excluded from both metrics.
"""
import argparse
import concurrent.futures
import contextlib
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

from bench_pair import SUITE, digest, verify
from bench_search import Mcp


class Reader(Mcp):
    """Use the same query, wire protocol and timer for either launch mode."""

    def __init__(self, proc):
        self.p = proc
        self.id = 0
        self.call("initialize", {"protocolVersion": "2025-06-18", "capabilities": {},
                                 "clientInfo": {"name": "bench_shared", "version": "1"}})
        self.send({"jsonrpc": "2.0", "method": "notifications/initialized"})

    def sample(self, query):
        ms, hits = self.search(query)
        if not isinstance(hits, list) or len(hits) > 10:
            raise ValueError("invalid MCP response")
        return {"ms": ms, "sha256": digest(json.dumps(hits, sort_keys=True).encode()), "hits": len(hits)}


def memory(processes):
    """Take one post-query snapshot. All readers and bridges must still be alive."""
    samples = []
    for role, proc in processes:
        if proc.poll() is not None:
            raise RuntimeError(f"{role} exited before sampling")
        rss = subprocess.check_output(["ps", "-p", str(proc.pid), "-o", "rss="], timeout=5)
        sample = {"role": role, "rss_mib": int(rss.strip()) / 1024}
        if sys.platform == "linux":
            try:
                fields = Path(f"/proc/{proc.pid}/smaps_rollup").read_text().splitlines()
                sample["pss_mib"] = int(next(s for s in fields if s.startswith("Pss:")).split()[1]) / 1024
            except (FileNotFoundError, PermissionError, StopIteration):
                pass
        samples.append(sample)
    if any(p.poll() is not None for _, p in processes):
        raise RuntimeError("a process exited during sampling")
    pss = sum(s["pss_mib"] for s in samples) if all("pss_mib" in s for s in samples) else None
    return {"processes": samples, "sum_rss_mib": sum(s["rss_mib"] for s in samples), "sum_pss_mib": pss}


@contextlib.contextmanager
def children(binary, env, stack):
    processes = []

    def spawn(role, *args):
        piped = role != "server"
        p = subprocess.Popen([binary, *args], env=env, text=True,
                             stdin=subprocess.PIPE if piped else subprocess.DEVNULL,
                             stdout=subprocess.PIPE if piped else subprocess.DEVNULL)
        processes.append((role, p))
        if piped:
            stack.callback(p.stdout.close)
            stack.callback(p.stdin.close)
        return p

    try:
        yield spawn, processes
    finally:
        # Stop children before waiting on the thread pool. This also unblocks
        # threads inside readline() when an MCP request has timed out.
        for _, p in reversed(processes):
            if p.poll() is None:
                p.terminate()
        for _, p in reversed(processes):
            try:
                p.wait(timeout=3)
            except subprocess.TimeoutExpired:
                p.kill()
                p.wait(timeout=3)


def measure(binary, root, env, queries, count, shared, repeat, timeout):
    with contextlib.ExitStack() as stack:
        temp = stack.enter_context(tempfile.TemporaryDirectory(dir="/tmp"))
        streams = stack.enter_context(contextlib.ExitStack())
        pool = stack.enter_context(concurrent.futures.ThreadPoolExecutor(count))
        spawn, processes = stack.enter_context(children(binary, env, streams))
        started = time.perf_counter()
        if shared:
            socket = Path(temp) / "s"
            server = spawn("server", "share", "--root", root, "--socket", socket)
            while not socket.is_socket():
                if server.poll() is not None or time.perf_counter() - started > timeout:
                    raise RuntimeError("shared server failed to start")
                time.sleep(0.01)
            clients = [spawn("bridge", "mcp", "--socket", socket) for _ in range(count)]
        else:
            clients = [spawn("independent", "mcp", "--root", root) for _ in range(count)]

        def ready(child):
            reader = Reader(child)
            reader.sample("configuration file")
            return reader, 1000 * (time.perf_counter() - started)

        readers = list(pool.map(ready, clients, timeout=timeout))
        startup = [ms for _, ms in readers]

        def batch(i):
            cl = readers[i][0]
            out = []
            for k in range(len(queries) * repeat):
                j = (k + i) % len(queries)
                out.append(dict(task=j, **cl.sample(queries[j])))
            return out

        start = time.perf_counter()
        responses = list(pool.map(batch, range(count), timeout=timeout))
        elapsed = time.perf_counter() - start
        usage = memory(processes)
        times = sorted(q["ms"] for batch in responses for q in batch)
        return {"mode": "shared" if shared else "independent", "readers": count,
                "ready_ms": startup, "all_ready_ms": max(startup), "warm_qps": len(times) / elapsed,
                "p50_ms": statistics.median(times), "p95_ms": times[math.ceil(.95 * len(times)) - 1],
                **usage, "samples": responses}


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    for key in ("binary", "corpus", "output"):
        ap.add_argument(key, type=Path)
    specs = {x["name"]: x for x in json.loads((SUITE / "repos.json").read_text())}
    ap.add_argument("--repo", choices=specs, default="rust-analyzer")
    ap.add_argument("--readers", type=int, nargs="+", default=[1, 4, 8])
    ap.add_argument("--threads", type=int, default=2, help="Rayon workers per independent engine")
    ap.add_argument("--equal-workers", action="store_true",
                    help="give the shared server --threads times the number of readers")
    ap.add_argument("--pairs", type=int, default=1)
    ap.add_argument("--repeat", type=int, default=1)
    ap.add_argument("--timeout", type=int, default=120, help="seconds per phase")
    ap.add_argument("--keywords", action="store_true")
    args = ap.parse_args()
    if sys.platform not in ("linux", "darwin") or min(*args.readers, args.threads, args.pairs, args.repeat, args.timeout) < 1:
        ap.error("requires macOS or Linux and positive counts")
    if max(args.readers) > 64:
        ap.error("shared server accepts at most 64 clients")
    binary = args.binary.resolve(strict=True)
    root = (args.corpus / args.repo).resolve(strict=True)
    revision = specs[args.repo]["revision"]
    verify(root, revision)
    raw = (SUITE / "annotations" / (args.repo + ".json")).read_bytes()
    queries = [t["query"] for t in json.loads(raw)]
    report = {"repo": args.repo, "revision": revision, "binary": digest(binary.read_bytes()),
              "annotations": digest(raw), "queries": queries, "platform": platform.platform(),
              "cpus": os.cpu_count(), "equal_workers": args.equal_workers,
              "rayon_threads_per_engine": None if args.equal_workers else args.threads,
              "independent_threads_per_engine": args.threads,
              "workers": "Configured Rayon worker budgets exclude stdio bridges. OS and helper thread counts may differ.",
              "memory": "Post-batch process snapshots in MiB. Summed RSS double-counts shared pages. "
                        "Summed PSS apportions them where available. Includes stdio bridges.",
              "repeat": args.repeat, "pairs": args.pairs, "runs": []}
    expected = {}
    with tempfile.TemporaryDirectory() as cache:
        env = {k: v for k, v in os.environ.items() if not k.startswith("REPOMAP_")}
        env.update(REPOMAP_CACHE_DIR=cache, REPOMAP_EMBED="0" if args.keywords else "1",
                   RAYON_NUM_THREADS=str(args.threads))
        index = json.loads(subprocess.check_output([binary, "index", root, "--json"], env=env, timeout=args.timeout))
        if not index["files"] or index["model"] != ("" if args.keywords else "potion-code-16M-v2"):
            raise ValueError("unexpected index or model, run repomap model first")
        report["index"] = {k: index[k] for k in ("files", "symbols", "chunks", "model")}
        for i, count in enumerate(args.readers):
            for pair in range(args.pairs):
                first = bool((i + pair) % 2)
                for shared in (first, not first):
                    engines = 1 if shared else count
                    workers = count * args.threads if shared and args.equal_workers else args.threads
                    group_env = dict(env, RAYON_NUM_THREADS=str(workers))
                    row = measure(binary, root, group_env, queries, count, shared, args.repeat, args.timeout)
                    row.update(engines=engines, rayon_threads_per_engine=workers, rayon_threads_total=engines * workers)
                    for reader in row["samples"]:
                        for q in reader:
                            if q["sha256"] != expected.setdefault(q["task"], q["sha256"]):
                                raise RuntimeError(f"changed reply for task {q['task']}")
                    report["runs"].append(dict(pair=pair, **row))
                    print(count, row["mode"], f"p50 {row['p50_ms']:.2f} ms, {row['warm_qps']:.1f} q/s, "
                          f"sum RSS {row['sum_rss_mib']:.1f} MiB, sum PSS {row['sum_pss_mib']}", flush=True)
    verify(root, revision)
    args.output.write_text(json.dumps(report, indent=2) + "\n")


if __name__ == "__main__":
    main()
