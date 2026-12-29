"""Summary tables and shard aggregation for SWE-bench file localization."""

import json
import math
import re
import statistics
from pathlib import Path

KS = (1, 5, 10)
METHODS = ["main", "repomap", "repomap-keywords", "bm25", "semble"]
LABELS = {
    "main": "repomap `search`, before (`main`)",
    "repomap": "repomap `search`",
    "repomap-keywords": "repomap, keywords only (`REPOMAP_EMBED=0`)",
    "bm25": "BM25 over files",
    "semble": "semble",
}


def acc(rows, method, k, mode):
    vals = []
    for r in rows:
        v = r["methods"].get(method)
        if "error" in r or not v or "error" in v:
            raise ValueError(f"invalid result: {r['id']} / {method}")
        g = list(v["gold_ranks"].values())
        ok = [x is not None and x <= k for x in g]
        vals.append(all(ok) if mode == "all" else any(ok))
    return (100 * sum(vals) / len(vals), len(vals)) if vals else (float("nan"), 0)


def chunk_hit(rows, method, k):
    vals = []
    for r in rows:
        v = r["methods"].get(method)
        if "error" in r or not v or "error" in v:
            raise ValueError(f"invalid result: {r['id']} / {method}")
        if v.get("chunk_rank") == "n/a":
            continue
        vals.append(v["chunk_rank"] is not None and v["chunk_rank"] <= k)
    return 100 * sum(vals) / len(vals) if vals else float("nan")


def med(rows, method, key):
    xs = [r["methods"][method][key] for r in rows if method in r["methods"] and key in r["methods"][method]]
    return statistics.median(xs) if xs else float("nan")


def methods_of(rows):
    found = {m for r in rows for m, v in r["methods"].items() if "error" not in v}
    return [m for m in METHODS if m in found] + sorted(found - set(METHODS))


def tables(rows, run_note):
    used = methods_of(rows)
    n = len(rows)
    out = [f"{run_note} {n} instances scored.\n"]
    out.append("| Method | Acc@1 | Acc@5 | Acc@10 | Hit@1 | Hit@5 | Hit@10 | Chunk@5 | Chunk@10 | index, median | query, median |")
    out.append("|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|")
    for mth in used:
        a = [acc(rows, mth, k, "all")[0] for k in KS]
        h = [acc(rows, mth, k, "any")[0] for k in KS]
        c = [chunk_hit(rows, mth, k) for k in (5, 10)]
        cs = [f"{x:.1f}" if not math.isnan(x) else "" for x in c]
        out.append(f"| {LABELS.get(mth, mth)} | " + " | ".join(f"{x:.1f}" for x in a + h) + f" | {cs[0]} | {cs[1]} | {med(rows, mth, 'index_ms') / 1000:.1f} s | {med(rows, mth, 'query_ms'):.0f} ms |")
    out.append("\nAcc@10 by repository (every gold file in the top 10 files):\n")
    repos = sorted({r["repo"] for r in rows})
    out.append("| Repository | instances | " + " | ".join(LABELS.get(m, m) for m in used) + " | repomap index, median | repomap query, median |")
    out.append("|---|---:|" + "---:|" * len(used) + "---:|---:|")
    for repo in repos:
        sub = [r for r in rows if r["repo"] == repo]
        out.append(f"| {repo} | {len(sub)} | " + " | ".join(f"{acc(sub, m, 10, 'all')[0]:.1f}" for m in used) + f" | {med(sub, 'repomap', 'index_ms') / 1000:.1f} s | {med(sub, 'repomap', 'query_ms'):.0f} ms |")
    return "\n".join(out)


def summarize(manifest_path, out, shards, docs, note, smoke=False, only=(), skip=(), baseline=None, variants=None, shard_count=1, *, planned_methods_fn, selection_fn):
    # The expected coverage comes from the manifest and caller's frozen plan,
    # never from whichever successful rows happened to reach the merger.
    m = json.loads(Path(manifest_path).read_text())
    items = selection_fn(m, smoke, only)
    ids = [i["id"] for i in items]
    methods = planned_methods_fn(skip, baseline, variants)
    if not ids or shard_count < 1:
        raise ValueError("empty or invalid planned coverage")
    expected = {"dataset": m["dataset"], "revision": m["revision"], "ids": ids,
                "methods": methods, "shards": shard_count}
    size = math.ceil(len(ids) / shard_count)
    rows, seen = [], set()
    for s in shards:
        data = json.loads(Path(s).read_text())
        plan = data.get("plan", {})
        idx = plan.get("shard")
        if (not isinstance(idx, int) or not 0 <= idx < shard_count or idx in seen
                or plan != {**expected, "shard": idx}):
            raise ValueError(f"invalid or duplicate shard plan: {s}")
        seen.add(idx)
        batch = data["results"]
        if [r["id"] for r in batch] != ids[idx * size:(idx + 1) * size]:
            raise ValueError(f"missing, duplicate or unexpected IDs: {s}")
        rows.extend(batch)
    if seen != set(range(shard_count)):
        raise ValueError("missing planned shards")
    by_id = {i["id"]: i for i in items}
    for r in rows:
        gold = by_id[r["id"]]["gold"]
        if "error" in r or set(r["methods"]) != set(methods):
            raise ValueError(f"failed checkout or missing/unexpected methods: {r['id']}")
        for method, v in r["methods"].items():
            if ("error" in v or set(v.get("gold_ranks", {})) != set(gold)
                    or "chunk_rank" not in v or "index_ms" not in v or "query_ms" not in v
                    or (v.get("chunk_rank") == "n/a") != (method == "bm25")):
                raise ValueError(f"failed or incomplete result: {r['id']} / {method}")
    rows.sort(key=lambda r: r["id"])
    summary = {}
    for mth in methods_of(rows):
        summary[mth] = {
            **{f"acc@{k}": round(acc(rows, mth, k, "all")[0], 2) for k in KS},
            **{f"hit@{k}": round(acc(rows, mth, k, "any")[0], 2) for k in KS},
            "chunk@5": None if math.isnan(chunk_hit(rows, mth, 5)) else round(chunk_hit(rows, mth, 5), 2), "chunk@10": None if math.isnan(chunk_hit(rows, mth, 10)) else round(chunk_hit(rows, mth, 10), 2),
            "scored": acc(rows, mth, 1, "all")[1],
            "errors": sum(1 for r in rows if "error" in r["methods"].get(mth, {})),
            "index_ms_median": round(med(rows, mth, "index_ms")),
            "query_ms_median": round(med(rows, mth, "query_ms"), 1),
        }
    with open(out, "w") as result_file:
        json.dump({"dataset": m["dataset"], "revision": m["revision"], "plan": expected, "summary": summary, "results": rows}, result_file, separators=(",", ":"))
    text = tables(rows, note)
    print(text)
    if docs:
        d = Path(docs).read_text()
        new = re.sub(r"(<!-- LOC:START -->\n).*?(\n<!-- LOC:END -->)", lambda mm: mm.group(1) + text + mm.group(2), d, flags=re.S)
        Path(docs).write_text(new)
