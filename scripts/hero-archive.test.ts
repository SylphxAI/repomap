import { test, expect } from "bun:test";
import { readFileSync, mkdtempSync, mkdirSync, writeFileSync, rmSync } from "node:fs";
import { join } from "node:path";
const root = join(import.meta.dirname, "..");
// Keep the September archive tied to its original measurements.

const methods = ["repomap", "semble", "bm25"] as const;
const ks = [1, 5, 10] as const;
const measuredHead = "0f8bdad7550eeb6f9b6decc54fc4b80c371d45a9";
const shortHead = measuredHead.slice(0, 7);
type HistoricalData = {
  count: number;
  tuningCount: number;
  scores: Record<string, Record<string, number>>;
  ndcg: { repomap: number; semble: number };
};

function readArchive(root = "."): HistoricalData {
  const read = (path: string) => readFileSync(`${root}/${path}`, "utf8");
  const result = JSON.parse(read("bench/localization/results.json"));
  const verified = JSON.parse(read("bench/localization/manifest.json"));
  const tuning = JSON.parse(read("bench/localization/manifest-tune.json"));
  const ids = new Set(verified.items.map((item: { id: string }) => item.id));
  if (ids.size !== verified.instances || tuning.items.length !== tuning.instances ||
      result.results.length !== verified.instances || result.revision !== verified.revision ||
      result.dataset !== verified.dataset || result.evaluation.verified_evaluations !== 1 ||
      tuning.items.some((item: { id: string }) => ids.has(item.id))) {
    throw new Error("Hero needs complete Verified results and a disjoint tuning split");
  }
  if (result.evaluation.head !== measuredHead || result.evaluation.run !== 36781120696) {
    throw new Error("Historical chart data must match the September 2026 run");
  }
  const seen = new Set<string>();
  for (const row of result.results) {
    if (!ids.has(row.id) || seen.has(row.id) || !row.gold.length) {
      throw new Error("Hero result IDs must match Verified exactly");
    }
    seen.add(row.id);
  }
  for (const method of methods) {
    const summary = result.summary[method];
    if (summary.scored !== verified.instances || summary.errors !== 0) {
      throw new Error(`Incomplete hero method: ${method}`);
    }
    for (const k of ks) {
      const correct = result.results.filter((row: { gold: string[]; methods: Record<string, { gold_ranks: Record<string, number | null> }> }) =>
        row.gold.every(file => {
          const rank = row.methods[method]?.gold_ranks[file];
          return typeof rank === "number" && rank >= 1 && rank <= k;
        })).length;
      const measured = Number((100 * correct / verified.instances).toFixed(1));
      if (summary[`acc@${k}`] !== measured) throw new Error(`Hero summary mismatch: ${method} Acc@${k}`);
    }
  }
  // The public search results are committed as a table, not a second JSON source.
  const search = read("docs/benchmarks-september-2026.md").split("<!-- SEARCH:START -->")[1]?.split("**Large repositories**")[0];
  if (!search?.includes("actions/runs/36781120651") || !search.includes("`" + shortHead + "`")) {
    throw new Error("Historical search and localization charts must use the same revision");
  }
  const score = (label: string) => {
    const row = search.split("\n").find(line => line.startsWith(`| ${label} |`));
    const value = row ? Number(row.split("|")[2].trim()) : NaN;
    if (!Number.isFinite(value) || value < 0 || value > 1) throw new Error(`Missing public NDCG: ${label}`);
    return value;
  };
  return {
    count: verified.instances,
    tuningCount: tuning.instances,
    scores: result.summary,
    ndcg: { repomap: score("repomap, frozen defaults"), semble: score("semble, same runner") },
  };
}

// Fixtures live in this private checkout, not another session's temp tree.
function changedFixture(change: (files: Record<string, any>) => void) {
  const dir = mkdtempSync(join(root, ".hero-test-"));
  const names = ["bench/localization/results.json", "bench/localization/manifest.json", "bench/localization/manifest-tune.json"];
  const files = Object.fromEntries(names.map(name => [name, JSON.parse(readFileSync(join(root, name), "utf8"))]));
  files["docs/benchmarks-september-2026.md"] = readFileSync(join(root, "docs/benchmarks-september-2026.md"), "utf8");
  try {
    change(files);
    mkdirSync(join(dir, "bench/localization"), { recursive: true });
    mkdirSync(join(dir, "docs"));
    for (const name of names) writeFileSync(join(dir, name), JSON.stringify(files[name]));
    writeFileSync(join(dir, "docs/benchmarks-september-2026.md"), files["docs/benchmarks-september-2026.md"]);
    expect(() => readArchive(dir)).toThrow();
  } finally {
    rmSync(dir, { recursive: true });
  }
}

test("reject summary drift rather than drawing unsupported values", () => {
  changedFixture(files => { files["bench/localization/results.json"].summary.repomap["acc@10"] = 99; });
});

test("reject incomplete or duplicated Verified results", () => {
  changedFixture(files => { files["bench/localization/results.json"].results.pop(); });
  changedFixture(files => {
    const rows = files["bench/localization/results.json"].results;
    rows[1] = rows[0];
  });
});

test("reject overlapping tuning IDs and repeated Verified evaluations", () => {
  changedFixture(files => {
    files["bench/localization/manifest-tune.json"].items[0].id = files["bench/localization/manifest.json"].items[0].id;
  });
  changedFixture(files => { files["bench/localization/results.json"].evaluation.verified_evaluations = 2; });
});

test("historical captions require the measured run and revision", () => {
  expect(readArchive(root).ndcg).toEqual({ repomap: 0.845, semble: 0.851 });
  changedFixture(files => { files["bench/localization/results.json"].evaluation.head = "different"; });
  changedFixture(files => { files["bench/localization/results.json"].evaluation.run = 0; });
  for (const provenance of ["actions/runs/36781120651", "frozen defaults at `0f8bdad`"]) {
    changedFixture(files => {
      files["docs/benchmarks-september-2026.md"] = files["docs/benchmarks-september-2026.md"].replace(provenance, "different");
    });
  }
});
