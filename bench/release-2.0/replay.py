"""Recompute release figures from saved observations. No network or dependencies."""
import json
import math
import random
from collections import defaultdict
from pathlib import Path
from statistics import mean, median

ROOT = Path(__file__).resolve().parent


def read(name, n):
    rows = [json.loads(line) for line in (ROOT / (name + ".jsonl")).read_text().splitlines()]
    assert len(rows) == n
    return rows


def score(record, ranges):
    ranks = [n for n in record["ranks"] if n is not None]
    assert len(record["ranks"]) == len(ranges) and ranges
    assert len(set(ranks)) == len(ranks) and all(1 <= n <= 100 for n in ranks)
    all_at = lambda k: int(len(ranks) == len(ranges) and max(ranks) <= k)
    gain = lambda n: 1 / math.log2(1 + n)
    ideal = sum(gain(n) for n in range(1, min(10, len(ranges)) + 1))
    discount = sum(gain(n) for n in ranks if n <= 10)
    raw, overlap, exact = set(), False, False
    for position, index, start, end in record["hits"]:
        assert 1 <= position <= 10 and 0 <= index < len(ranges)
        assert 1 <= record["ranks"][index] <= position
        raw.add(index)
        if start is None:
            continue
        assert 1 <= start <= end
        for a, b in ranges[index]:
            overlap |= start <= b and a <= end
            exact |= (start, end) == (a, b)
    return dict(top1=int(1 in ranks), all1=all_at(1), all5=all_at(5), all10=all_at(10),
                raw10=len(raw) == len(ranges), line=overlap, exact=exact, ndcg=discount / ideal)


def paired_intervals(rows, current, prior):
    for label, key in [("top1", "top1"), ("all10", "all10"), ("multi", "all10"),
                       ("line", "line"), ("exact", "exact")]:
        clusters = defaultdict(list)
        for row, x, y in zip(rows, current, prior):
            if label != "multi" or len(row["ranges"]) > 1:
                clusters[row["repo"]].append(x[key] - y[key])
        groups = defaultdict(list)
        cohort = {row["repo"]: row["cohort"] for row in rows}
        for repo in sorted(clusters):
            groups[cohort[repo]].append(sum(clusters[repo]))
        rng = random.Random(20261223)
        n = sum(map(len, clusters.values()))
        assert n == (72 if label == "multi" else 120)
        # Equal cluster sizes within each reported comparison (3 or 5 tasks per repo).
        draws = sorted(100 * sum(sum(rng.choices(g, k=len(g))) for g in groups.values()) / n
                       for _ in range(10000))
        print(" ", label, "paired 95% interval (pp)", round(draws[250], 2), round(draws[9749], 2))


def localization():
    gold = json.loads((ROOT.parent / "localization/manifest.json").read_text())["items"]
    labels = {t["id"]: [t["gold"][p] for p in sorted(t["gold"])] for t in gold}
    verified = read("verified", 500)
    assert len(labels) == 500 and set(labels) == {t["id"] for t in verified}
    for t in verified:
        t["ranges"] = labels[t["id"]]
    blind = read("study-d", 120)
    assert [t["id"] for t in blind] == [f"b{i:03}" for i in range(1, 121)]
    assert sum(any(t["ranges"]) for t in blind) == 109
    for panel, rows in [("Verified", verified), ("Study D", blind)] + [
        (c, [t for t in blind if t["cohort"] == c]) for c in "ABC"
    ]:
        multi = [i for i, row in enumerate(rows) if len(row["ranges"]) > 1]
        if panel != "Verified":
            assert len(multi) == (72 if panel == "Study D" else 24)
        for method in ["prior", "repomap", "semble"] + ([] if panel == "Verified" else ["spanner"]):
            values = [score(t[method], t["ranges"]) for t in rows]
            counts = {k: sum(v[k] for v in values) for k in values[0] if k != "ndcg"}
            counts["multi10"] = sum(values[i]["all10"] for i in multi)
            counts["ndcg"] = round(mean(x["ndcg"] for x in values), 4)
            print(panel, method, counts)
            if method == "prior":
                prior = values
            if method == "repomap":
                if panel == "Study D":
                    paired_intervals(rows, values, prior)
                wins = sum(x["all10"] > y["all10"] for x, y in zip(values, prior))
                losses = sum(x["all10"] < y["all10"] for x, y in zip(values, prior))
                print("  All@10 vs v1, wins / ties / losses", wins, len(rows) - wins - losses, losses)


def timing():
    data = read("timing", 96)
    ids = {r["id"] for r in data}
    assert len(ids) == 24
    for arm in sorted({r["engine"] for r in data}):
        rows = [r for r in data if r["engine"] == arm]
        assert len(rows) == 24 and {r["id"] for r in rows} == ids
        print(arm, "startup / warm ms, RSS MiB", median(r["first_ms"] for r in rows),
              median(median(r["trial_ms"]) for r in rows),
              median(median(r["rss_samples_mib"]) for r in rows))
        if rows[0]["restart_ms"]:
            print("  restart ms", median(median(r["restart_ms"]) for r in rows))


def systems():
    rows = read("search", 67)
    for panel, count in [("semble", 63), ("large", 4)]:
        group = [r for r in rows if r["panel"] == panel]
        assert len(group) == len({r["repo"] for r in group}) == count
        languages = {r["language"] for r in group}
        for method in ("prior", "repomap"):
            macro = mean(mean(r[method] for r in group if r["language"] == k) for k in languages)
            print(panel, method, "macro NDCG", round(macro, 5))
        print("  wins / losses", sum(r["repomap"] > r["prior"] for r in group),
              sum(r["repomap"] < r["prior"] for r in group))
    for x in read("runtime", 5):
        print("Round", x["round"], "run", x["run"])
        for method, v in x["snapshot"].items():
            assert len(v["cold_ms"]) == 12 and len(v["warm_ms"]) == 60
            print(" ", method, "first / cached / warm ms",
                  round(v["cold_ms"][0], 3), round(median(v["cold_ms"][1:]), 3), round(median(v["warm_ms"]), 3))
            if v.get("uss_bytes"):
                assert len(v["uss_bytes"]) == 64
                print("  private MiB", round(sum(v["uss_bytes"]) / 2**20, 2))
            if v.get("transfer_ms"):
                print("  fresh consumer ms", [round(t, 2) for t in v["transfer_ms"]])
        for repo, (before, after) in x["shared"].items():
            assert len(before) == len(after) == 4
            ratio = median(b / a for a, b in zip(before, after))
            print(" ", repo, "paired throughput change", f"{ratio - 1:+.1%}")
        scale = x["scale"]
        assert len(scale) == 36
        print("  500k median / max ms / count >= 5 ms", median(scale), max(scale), sum(t >= 5 for t in scale))
    times = []
    for x in read("impact", 96):
        assert x["matched"] and x["tests"] == ["test_account.py"] and x["broken"] == (x["turn"] % 2 == 0)
        findings = x["verification"]["diagnostics"]
        assert x["exit"] == x["broken"] == len(findings) == x["verification"]["checked_calls"]
        if findings:
            item = findings[0]
            assert (item["kind"], item["file"], item["line"]) == ("arity", "account.py", 4)
        times.extend([x["cli_ms"], x["mcp_ms"]])
    print("Impact under 50 ms / total / max", sum(t < 50 for t in times), len(times), max(times))


def agents():
    data = read("agents", 24)
    for run in ("final", "control"):
        group = [x for x in data if x["run"] == run]
        assert len(group) == len({(v["source"], v["task"]) for v in group}) == 12
        for arm in ("rg_cat", "v1", "candidate"):
            totals = {k: sum(x[arm][k] for x in group) for k in group[0][arm]}
            totals["lookups"] = totals["search_turns"] + len(group)
            print(run, arm, totals)


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("Run without -O so the receipt checks are active")
    localization()
    timing()
    systems()
    agents()
