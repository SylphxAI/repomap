"""Fit or evaluate compact file and span rankers on independent Git-subject data."""

import argparse
from collections import Counter
import gzip
import json
import os
from pathlib import Path

# Small matrix-vector products; avoid oversubscription and variable reductions.
os.environ["OPENBLAS_NUM_THREADS"] = "1"
os.environ["MKL_NUM_THREADS"] = "1"
os.environ["OMP_NUM_THREADS"] = "1"

import numpy as np
from scipy.optimize import minimize


VERSION = 1
L2 = 10.0


def folds(rows):
    """Assign whole repos largest first, deterministically balancing query count."""
    sizes = Counter(row["repo"] for row in rows)
    if len(sizes) < 2:
        raise ValueError("need multiple repositories")
    loads = [0] * min(5, len(sizes))
    assignment = {}
    for repo in sorted(sizes, key=lambda r: (-sizes[r], r)):
        fold = loads.index(min(loads))
        assignment[repo] = fold
        loads[fold] += sizes[repo]
    for fold in range(len(loads)):
        train, valid = [], []
        for row in rows:
            (valid if assignment[row["repo"]] == fold else train).append(row)
        yield train, valid


def matches(line, intervals):
    """2 for equal endpoints, 1 for any shared old-side line, 0 otherwise."""
    a, b = line["start"], line["end"]
    return max((2 if (a, b) == (c, d) else int(a <= d and c <= b) for c, d in intervals), default=0)


def groups(rows, kind):
    for row in rows:
        files, gold = row["files"], row["gold"]
        if kind == "file":
            yield files, [int(f["path"] in gold) for f in files]
        else:
            # Conditional on the file: no stacking of in-sample file predictions.
            for f in files:
                intervals = gold.get(f["path"])
                if intervals:
                    lines = f.get("lines", [])
                    yield lines, [matches(line, intervals) for line in lines]


def design(items, kind, features):
    """Only numeric x values and two explicit structural features per ranker."""
    x = np.array([[item["x"].get(key, 0) for key in features] for item in items], dtype=float)
    if not np.isfinite(x).all():
        raise ValueError("non-finite feature")
    x = np.sign(x) * np.log1p(np.abs(x))
    rank = np.arange(1, len(items) + 1, dtype=float)
    if kind == "file":
        prior = -np.log(rank)
        return np.column_stack((x, prior, 1 / rank)), prior
    width = [item["end"] - item["start"] + 1 for item in items]
    if min(width) < 1:
        raise ValueError("invalid span")
    return np.column_stack((x, np.log(width), 1 / rank)), np.zeros_like(rank)


def fit_ranker(rows, kind):
    useful = [
        (items, np.array(labels))
        for items, labels in groups(rows, kind)
        if labels and max(labels) > min(labels)
    ]
    # The input order already supplies the file rank.
    features = sorted(
        {
            key
            for items, _ in useful
            for item in items
            for key in item["x"]
            if key not in ("path", "repo") and (kind != "file" or key != "rank")
        }
    )
    size = len(features) + 2
    weights = np.zeros(size)
    if useful:
        counts = np.array([len(items) for items, _ in useful])
        starts = counts.cumsum() - counts
        x = np.empty((counts.sum(), size))
        prior = np.empty(len(x))
        target = np.empty(len(x))
        for start, (items, labels) in zip(starts, useful):
            group = slice(start, start + len(items))
            x[group], prior[group] = design(items, kind, features)
            best = labels == labels.max()
            target[group] = best / best.sum()
        scale = np.maximum(0.25, x.std(axis=0))
        x /= scale

        # Scale the ridge penalty, not the ranking prior. Centering cancels
        # within each group. Train on one unit of target mass per group.
        def objective(w):
            scores = prior + x @ w
            scores -= np.maximum.reduceat(scores, starts).repeat(counts)
            exp = np.exp(scores)
            total = np.add.reduceat(exp, starts)
            loss = np.log(total).sum() - target @ scores + 0.5 * L2 * (w @ w)
            grad = x.T @ (exp / total.repeat(counts) - target) + L2 * w
            return loss, grad

        result = minimize(objective, weights, jac=True, method="L-BFGS-B")
        if not result.success:
            raise RuntimeError("optimizer failed")
        weights = result.x / scale
    return {
        "signed_log1p": dict(zip(features, weights[:-2].tolist())),
        "neg_log_rank" if kind == "file" else "log_width": float(weights[-2]),
        "reciprocal_rank": float(weights[-1]),
        "groups": len(useful),
    }


def fit(rows):
    return {
        "version": VERSION,
        "l2": L2,
        "file": fit_ranker(rows, "file"),
        "span": fit_ranker(rows, "span"),
    }


def score(items, model, kind):
    if not items:
        return np.empty(0)
    ranker = model[kind]
    features = ranker["signed_log1p"]
    x, prior = design(items, kind, features)
    structural = ranker["neg_log_rank" if kind == "file" else "log_width"]
    weights = [*features.values(), structural, ranker["reciprocal_rank"]]
    return prior + x @ weights


def rank(row, model):
    files = row["files"]
    scores = score(files, model, "file")
    order = np.argsort(-scores, kind="stable")
    spans = []
    for i in order:
        f = files[i]
        lines = f.get("lines", [])
        if lines:
            logits = score(lines, model, "span")
            # log P(file) + log P(span | file), dropping query-wide constants.
            joint = scores[i] + logits - np.logaddexp.reduce(logits)
            spans.extend((s, f["path"], line) for s, line in zip(joint, lines))
    spans.sort(key=lambda t: -t[0])
    return [files[i]["path"] for i in order], spans


def evaluate(rows, model, stats):
    for row in rows:
        gold = row["gold"]
        if not gold:
            stats["empty_gold"] += 1
            continue
        baseline = [f["path"] for f in row["files"]]
        learned, spans = rank(row, model)
        stats["queries"] += 1
        multi = len(gold) > 1
        stats["multi"] += multi
        covered = gold.keys() <= set(baseline)
        stats["all_candidates"] += covered
        for k in (1, 5, 10):
            stats[f"all@{k}_candidates"] += covered and len(gold) <= k
        stats["any_candidates"] += bool(gold.keys() & set(baseline))
        stats["multi_candidates"] += multi and covered
        for kind, paths in [("baseline", baseline), ("learned", learned)]:
            rr = next((1 / i for i, p in enumerate(paths, 1) if p in gold), 0)
            stats[kind, "mrr"] += rr
            stats[kind, "acc@1"] += rr == 1
            stats[kind, "multi_acc@1"] += multi and rr == 1
            if multi:
                stats[kind, "multi_mrr"] += rr
            for k in (1, 5, 10):
                hit = gold.keys() <= set(paths[:k])
                stats[kind, f"all@{k}"] += hit
                stats[kind, f"multi_all@{k}"] += multi and hit
        if any(gold.values()):
            stats["span_queries"] += 1
            labels = [matches(line, gold.get(path, [])) for _, path, line in spans]
            if "raw" in row:
                stats["raw_count"] += 1
                raw = [matches(line, gold.get(line["path"], [])) for line in row["raw"][:10]]
                stats["raw_exact"] += max(raw, default=0) == 2
                stats["raw_overlap"] += max(raw, default=0) >= 1
            for name, threshold in [("exact", 2), ("overlap", 1)]:
                stats[name + "@10"] += max(labels[:10], default=0) >= threshold
                stats[name + "_candidates"] += max(labels, default=0) >= threshold


def report(stats):
    def rate(key, count):
        return stats[key] / stats[count] if stats[count] else None

    result = {key: stats[key] for key in ("queries", "empty_gold", "multi", "span_queries")}
    for kind in ("baseline", "learned"):
        result[kind] = {
            prefix + metric: rate((kind, prefix + metric), count)
            for prefix, count in [("", "queries"), ("multi_", "multi")]
            for metric in ("mrr", "acc@1", "all@1", "all@5", "all@10")
        }
    result["ceiling"] = {
        key: rate(key + "_candidates", count)
        for key, count in [
            ("all", "queries"),
            ("any", "queries"),
            ("multi", "multi"),
            ("exact", "span_queries"),
            ("overlap", "span_queries"),
        ]
    }
    for k in (1, 5, 10):
        result["ceiling"][f"all@{k}"] = rate(f"all@{k}_candidates", "queries")
    if stats['raw_count'] == stats['span_queries']:
        result['baseline'].update({key + '@10': rate('raw_' + key, 'span_queries') for key in ('exact', 'overlap')})
    result["learned"].update({key: rate(key, "span_queries") for key in ("exact@10", "overlap@10")})
    return result


def run(data, model_path, test):
    if data.resolve() == model_path.resolve():
        raise ValueError("input and model must differ")
    with gzip.open(data, "rt", encoding="utf-8") as stream:
        rows = [json.loads(line) for line in stream]
    if not rows:
        raise ValueError("empty input")
    stats = Counter()
    if test:
        model = json.loads(model_path.read_text())
        if model["version"] != VERSION:
            raise ValueError("unknown model")
        evaluate(rows, model, stats)
        mode = "frozen"
    else:
        for train, valid in folds(rows):
            evaluate(valid, fit(train), stats)
        model = fit(rows)
        model_path.write_text(json.dumps(model, indent=2, allow_nan=False) + "\n")
        mode = "repo_oof"
    repos = len({row["repo"] for row in rows})
    return {"mode": mode, "repos": repos, "folds": 0 if test else min(5, repos), **report(stats)}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--test", action="store_true", help="evaluate a frozen model")
    parser.add_argument("data", type=Path)
    parser.add_argument("model", type=Path)
    args = parser.parse_args()
    try:
        print(json.dumps(run(args.data, args.model, args.test), indent=2, allow_nan=False))
    except (
        OSError,
        EOFError,
        ValueError,
        KeyError,
        TypeError,
        RuntimeError,
        OverflowError,
        AttributeError,
    ):
        parser.error("check input schema, repo count (training needs >=2), model and optimizer")
