#!/usr/bin/env python3
"""Paired shared-index throughput on pinned source-derived and repeated workloads."""

import argparse
import concurrent.futures
import contextlib
import json
import math
import os
import platform
import re
import statistics
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

from bench_shared import SUITE, Reader, children, digest, memory, verify

HERE = Path(__file__).resolve().parent
PINS = {
    "rust-analyzer": "aaddfb73fd95f2c0bf001b474dca91ae28bcce3a",
    "django": "75c4403f07b8ad25893f7832dbe8fc6814b53b2d",
}
# Keep the full source-derived workload stable across operating systems and runs.
SOURCE_DIGESTS = {
    "rust-analyzer": "deb7cc537da8a5ef53ab7d62dd149e7748d519502351086a8b51330fc1cf06d2",
    "django": "361f002f4847052c63f8a4420d9e1986ca76eb9bebfe88b791f3bf09ea7ed05b",
}
DEFS = re.compile(
    r"^[ \t]*(?:pub(?:\([^)]*\))?\s+)?(?:async\s+)?(?:const\s+)?(?:fn|def)\s+([a-z][a-z_0-9]+)\s*(?:\(|<)",
    re.MULTILINE,
)
# Fixed exclusions for this source-name sample. Apply before selecting by digest.
SKIP = re.compile(
    r"(?:test|fixtures?|snapshots?|bench|generated|migrations?|security|unsafe|crypt|password|secrets?|tokens?|auth|login|hash|cipher|vulnerab|exploit|virus|malware|inject|sanitize|escape|digest|rsa|sha256|signing|ssl|graphql)",
    re.IGNORECASE,
)
CLIENTS = 8
WARMUP = "configuration file"


def check(ok, msg):
    if not ok:
        raise ValueError(msg)


def fingerprint(value):
    return digest(json.dumps(value, sort_keys=True, separators=(",", ":")).encode())


def tasks_for(root, repo):
    python = repo == "django"
    folder = root / ("django" if python else "crates")
    candidates = {}
    for path in sorted(folder.rglob("*.py" if python else "*.rs")):
        name = path.relative_to(root).as_posix()
        if path.is_symlink() or SKIP.search(name) or (not python and "/src/" not in name):
            continue
        src = path.read_text(encoding="utf-8")
        if not python:
            src = src.partition("#[cfg(test)]\nmod tests {")[0]
        module = path.stem
        if module in ("__init__", "mod", "lib", "main"):
            module = path.parent.name if path.parent.name != "src" else path.parent.parent.name
        module = module.replace("_", " ").replace("-", " ").strip()
        for match in DEFS.finditer(src):
            sym = match.group(1)
            if not (2 <= len(sym.split("_")) <= 6 and 9 <= len(sym) <= 60) or SKIP.search(sym):
                continue
            label = sym.replace("_", " ")
            # Skip names repeated across paths to avoid treating one definition as canonical.
            candidates.setdefault(sym, []).append((module, label, name))
    names = [s for s, v in candidates.items() if len(v) == 1]
    names.sort(key=lambda s: digest((PINS[repo] + " " + s).encode()))
    tasks = []
    words = set()
    for sym in names:
        mod, label, path = candidates[sym][0]
        ident = len(tasks) % 2 == 0
        text = sym if ident else " ".join(label.split()) + " in " + mod
        key = " ".join(text.lower().split())
        if key in words or key == WARMUP or len(text.encode()) > 128:
            continue
        tasks.append(
            {"query": text, "kind": "identifier" if ident else "description", "path": path, "symbol": sym}
        )
        words.add(key)
        if len(tasks) == CLIENTS * 60:
            break
    check(len(tasks) == CLIENTS * 60, f"{repo}: insufficient unique source prompts")
    return tasks


def plan_for(arm, tasks, turn, n):
    check(len({t["query"].casefold() for t in tasks}) == len(tasks), "duplicate prompt")
    if arm == "repeat":
        check(len(tasks) == 15, "repeat task count")
        return [[(j + i) % 15 for j in range(90)] for i in range(CLIENTS)]
    check(arm == "novel" and n in range(2, 61, 2) and len(tasks) == n * CLIENTS, "novel task count")
    # Interleave 30 identifiers with 30 descriptions per stream, and rotate streams.
    plan = [
        [(k // 2 * CLIENTS + (i + turn) % CLIENTS) * 2 + (k + i + turn) % 2 for k in range(n)]
        for i in range(CLIENTS)
    ]
    check(sorted(q for ids in plan for q in ids) == list(range(CLIENTS * n)), "unique coverage")
    return plan


def validate(samples, plan, expected):
    """Require a full replay and matching ordered results for each binary."""
    check(len(samples) == len(plan) == CLIENTS, "missing client")
    for stream, ids in zip(samples, plan):
        check([q["task"] for q in stream] == ids, "missing or out-of-order reply")
        for q in stream:
            check(0 < q["hits"] <= 10, "invalid hit count")
            check(math.isfinite(q["ms"]) and q["ms"] > 0, "invalid latency")
            check(
                expected.setdefault(q["task"], q["sha256"]) == q["sha256"],
                f"task {q['task']} answer changed across deployments",
            )


def pct(values, q):
    return sorted(values)[math.ceil(len(values) * q) - 1]


def measure(binary, root, env, tasks, plan, shared, timeout):
    workers = CLIENTS if shared else 1
    with contextlib.ExitStack() as stack:
        temp = Path(stack.enter_context(tempfile.TemporaryDirectory(dir="/tmp")))
        streams = stack.enter_context(contextlib.ExitStack())
        pool = stack.enter_context(concurrent.futures.ThreadPoolExecutor(CLIENTS))
        spawn, processes = stack.enter_context(
            children(binary, dict(env, RAYON_NUM_THREADS=str(workers)), streams)
        )
        started = time.perf_counter()
        if shared:
            sock = temp / "s"
            server = spawn("server", "share", "--root", root, "--socket", sock)
            while not sock.is_socket():
                if server.poll() is not None or time.perf_counter() - started > timeout:
                    raise RuntimeError("Server startup failed")
                time.sleep(0.005)
            procs = [spawn("bridge", "mcp", "--socket", sock) for _ in plan]
        else:
            procs = [spawn("independent", "mcp", "--root", root) for _ in plan]

        def connect(proc):
            reader = Reader(proc)
            check(reader.sample(WARMUP)["hits"] > 0, "warmup returned no hits")
            return reader

        readers = list(pool.map(connect, procs, timeout=timeout))
        ready_ms = 1000 * (time.perf_counter() - started)
        begin = []
        barrier = threading.Barrier(CLIENTS, action=lambda: begin.append(time.perf_counter()), timeout=timeout)

        def run(i):
            result = []
            barrier.wait()
            for j in plan[i]:
                result.append(dict(task=j, **readers[i].sample(tasks[j]["query"])))
            return result

        samples = list(pool.map(run, range(CLIENTS), timeout=timeout))
        wall = time.perf_counter() - begin[0]
        times = [q["ms"] for s in samples for q in s]
        return dict(
            mode="shared" if shared else "independent",
            engines=1 if shared else CLIENTS,
            rayon_each=workers,
            ready_ms=ready_ms,
            elapsed_s=wall,
            qps=len(times) / wall,
            p50_ms=statistics.median(times),
            p95_ms=pct(times, 0.95),
            p99_ms=pct(times, 0.99),
            **memory(processes),
            samples=samples,
        )


def summary(rows):
    keys = ["ready_ms", "qps", "p50_ms", "p95_ms", "p99_ms", "sum_rss_mib"]
    if all(r["sum_pss_mib"] is not None for r in rows):
        keys.append("sum_pss_mib")
    med = {}
    for key in sorted({r["version"] for r in rows}):
        by = {m: [r for r in rows if r["version"] == key and r["mode"] == m] for m in ["independent", "shared"]}
        stats = {m: {k: statistics.median(x[k] for x in v) for k in keys} for m, v in by.items()}
        pairs = [s["qps"] / i["qps"] for i, s in zip(by["independent"], by["shared"])]
        stats["paired_qps_ratios"] = pairs
        stats["median_paired_qps_ratio"] = statistics.median(pairs)
        stats["median_paired_rss_ratio"] = statistics.median(
            s["sum_rss_mib"] / i["sum_rss_mib"] for i, s in zip(by["independent"], by["shared"])
        )
        med[key] = stats
    return med


def invoke(args, repo, bins, offset):
    root = (args.corpus / repo).resolve(strict=True)
    spec = next(s for s in json.loads((SUITE / "repos.json").read_bytes()) if s["name"] == repo)
    check(spec["revision"] == PINS[repo], "revision drift")
    verify(root, PINS[repo])
    tasksets = {}
    if args.arm != "repeat":
        tasks = tasks_for(root, repo)
        check(fingerprint(tasks) == SOURCE_DIGESTS[repo], f"{repo}: generated prompts changed")
        tasksets["novel"] = tasks[: CLIENTS * args.queries]
    if args.arm != "novel":
        tasksets["repeat"] = [
            {"query": q["query"], "kind": "annotation"}
            for q in json.loads((SUITE / "annotations" / (repo + ".json")).read_bytes())
        ]
    report = {"pin": PINS[repo], "indexes": {}, "arms": {}}
    with contextlib.ExitStack() as stack:
        envs = {}
        if not args.prepare:
            for label, binary in bins.items():
                env = {k: v for k, v in os.environ.items() if not k.startswith("REPOMAP_")}
                env.update(
                    REPOMAP_CACHE_DIR=stack.enter_context(tempfile.TemporaryDirectory()),
                    REPOMAP_EMBED="1",
                    RAYON_NUM_THREADS="4",
                )
                if args.models:
                    env["SYLPHX_MODEL_DIR"] = str(args.models.resolve())
                index = json.loads(
                    subprocess.check_output([binary, "index", root, "--json"], env=env, timeout=args.timeout)
                )
                check(index["model"] == "potion-code-16M-v2" and index["files"] > 0, "unexpected index")
                report["indexes"][label] = {k: index[k] for k in ("files", "symbols", "chunks", "model")}
                envs[label] = env
        for arm, tasks in tasksets.items():
            entry = report["arms"][arm] = {"tasks": tasks, "task_sha256": fingerprint(tasks), "runs": []}
            print(repo, arm, len(tasks), entry["task_sha256"], flush=True)
            if args.prepare:
                continue
            expected = {v: {} for v in bins}
            for turn in range(args.rounds):
                plan = plan_for(arm, tasks, turn, args.queries)
                order = list(bins)
                if (turn + offset) % 2:
                    order.reverse()
                for ver in order:
                    shared_first = (turn + offset + (ver == "baseline")) % 2 == 1
                    for shared in (shared_first, not shared_first):
                        row = measure(bins[ver], root, envs[ver], tasks, plan, shared, args.timeout)
                        validate(row["samples"], plan, expected[ver])
                        entry["runs"].append(dict(turn=turn, version=ver, **row))
                        print(
                            repo,
                            arm,
                            turn,
                            ver,
                            row["mode"],
                            *(round(row[k], 2) for k in ("qps", "p95_ms", "sum_rss_mib")),
                            flush=True,
                        )
            check(all(len(v) == len(tasks) for v in expected.values()), "task coverage")
            entry["summary"] = summary(entry["runs"])
            if "baseline" in bins:
                entry["changed_between_versions"] = [
                    j for j in range(len(tasks)) if expected["baseline"][j] != expected["candidate"][j]
                ]
    verify(root, PINS[repo])
    return report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for k in ["binary", "baseline", "out"]:
        parser.add_argument("--" + k, type=Path, required=k == "out")
    parser.add_argument("--models", type=Path, help="override SYLPHX_MODEL_DIR")
    parser.add_argument("--corpus", type=Path, required=True, help="parent directory of the pinned checkouts")
    parser.add_argument("--prepare", action="store_true", help="only generate the prompts and record their hashes")
    parser.add_argument("--rounds", type=int, default=4)
    parser.add_argument("--timeout", type=int, default=120)
    parser.add_argument(
        "--queries", type=int, default=60, help="novel workload queries per client, even number from 2 to 60"
    )
    parser.add_argument("--arm", choices=["novel", "repeat", "both"], default="novel")
    parser.add_argument("--repo", action="append", choices=list(PINS))
    args = parser.parse_args()
    check(len(set(args.repo or [])) == len(args.repo or []), "duplicate repository")
    check(sys.platform in ("darwin", "linux") and args.timeout >= 1 and args.rounds >= 1, "arguments")
    check(args.queries in range(2, 61, 2), "--queries must be even 2..60")
    check(args.binary or args.prepare, "specify --binary or --prepare")
    bins = {k: b.resolve(strict=True) for k, b in [("candidate", args.binary), ("baseline", args.baseline)] if b}
    hashes = {k: digest(b.read_bytes()) for k, b in bins.items()}
    sources = [Path(__file__), *[HERE / f for f in ("bench_shared.py", "bench_pair.py", "bench_search.py")]]
    report = {
        "protocol": "stdio-search10-v1",
        "host": platform.platform(),
        "cpus": os.cpu_count(),
        "binary": hashes,
        "clients": CLIENTS,
        "rounds": args.rounds,
        "rayon_workers_total": CLIENTS,
        "source_sha256": {f.name: digest(f.read_bytes()) for f in sources},
        "timer": "RPC to JSON-RPC decode, nearest-rank p95. QPS covers full concurrent wall time including nested hit decode and digest.",
        "rss": "Post-batch service/bridge snapshot. Summed RSS can count shared pages repeatedly. No controller.",
        "repos": {},
    }
    for offset, repo in enumerate(args.repo or PINS):
        report["repos"][repo] = invoke(args, repo, bins, offset)
    check(hashes == {k: digest(b.read_bytes()) for k, b in bins.items()}, "binary drift")
    args.out.write_text(json.dumps(report, indent=2) + "\n")


if __name__ == "__main__":
    main()
