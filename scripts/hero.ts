// Release measurements only. No inference, tuning or network requests at build time.
import { readFileSync } from "node:fs";
import { createHash } from "node:crypto";

export const methods = ["repomap", "prior", "semble"] as const;
const labels = { repomap: "RepoMap 2.0", prior: "v1.11.0", semble: "Semble" };
const ks = [1, 5, 10] as const;
const shortHead = "640456a";
export type HeroData = {
  count: number;
  tuningCount: number;
  scores: Record<string, Record<string, number>>;
};
type Prediction = { ranks: (number | null)[] };
type Result = { id: string } & Record<typeof methods[number], Prediction>;

export function readHeroData(root = "."): HeroData {
  const read = (file: string) => readFileSync(`${root}/bench/${file}`, "utf8");
  const verified = JSON.parse(read("localization/manifest.json"));
  const tuning = JSON.parse(read("localization/manifest-tune.json"));
  const ids = new Map<string, number>(verified.items.map((x: { id: string; gold: object }) => [x.id, Object.keys(x.gold).length]));
  const dev = new Set(tuning.items.map((x: { id: string }) => x.id));
  const data = read("release-2.0/verified.jsonl").replaceAll("\r\n", "\n");
  const rows: Result[] = data.trim().split("\n").map(line => JSON.parse(line));
  if (ids.size !== 500 || verified.items.length !== ids.size || rows.length !== ids.size ||
      dev.size !== 300 || tuning.items.length !== dev.size || [...ids.keys()].some(id => dev.has(id))) {
    throw new Error("Expected 500 Verified and 300 disjoint development IDs");
  }
  for (const row of rows) {
    const size = ids.get(row.id);
    if (!size) throw new Error("Duplicate or unknown Verified issue");
    ids.delete(row.id);
    for (const method of methods) {
      const ranks = row[method].ranks;
      const found = ranks.filter(r => r !== null);
      if (ranks.length !== size || new Set(found).size !== found.length ||
          found.some(r => !Number.isInteger(r) || r < 1 || r > 100)) {
        throw new Error(`Invalid ranks for ${method} on ${row.id}`);
      }
    }
  }
  // The release replay is fixed. New measurements need new provenance and captions.
  if (createHash("sha256").update(data).digest("hex") !== "c3c5896c7245681b918c41af0486c3787cba00000c653f434f1befe31b498ee3") {
    throw new Error("Unexpected score data for run 51440667035");
  }
  const scores: HeroData["scores"] = {};
  for (const method of methods) {
    scores[method] = {};
    for (const k of ks) {
      const hits = rows.filter(row => row[method].ranks.every(rank => rank !== null && rank <= k));
      scores[method][`acc@${k}`] = 100 * hits.length / rows.length;
    }
  }
  return { count: rows.length, tuningCount: dev.size, scores };
}

const pct = (value: number) => `${value.toFixed(1)}%`;

// One CSS source for the self-contained SVG and the imported VitePress theme.
const darkChartTokens = "--surface:#0B0E14;--ink:#ffffff;--secondary:#AEB6C4;--grid:#1C2230;--repomap:#3987e5;--semble:#d95926;--prior:#199e70";
export const heroCss = `.localization-chart{--surface:#fcfcfb;--ink:#0b0b0b;--secondary:#52514e;--grid:#e8e8e4;--repomap:#2a78d6;--semble:#eb6834;--prior:#1baf7a;font-family:ui-sans-serif,system-ui,-apple-system,Segoe UI,sans-serif;font-size:19px}
@media(prefers-color-scheme:dark){:root.localization-chart{${darkChartTokens}}}
.dark .localization-chart{${darkChartTokens}}
.localization-chart text{fill:var(--ink)}.localization-chart .secondary{fill:var(--secondary)}.localization-chart .grid{stroke:var(--grid);stroke-width:1;fill:none}.localization-chart .repomap{fill:var(--repomap)}.localization-chart .semble{fill:var(--semble)}.localization-chart .prior{fill:var(--prior)}.localization-chart .group,.localization-chart .value{font-weight:600}.localization-chart .tick{font-size:17px}.localization-chart .tooltip{opacity:0}.localization-chart .bar:hover .tooltip,.localization-chart .bar:focus .tooltip{opacity:1}.localization-chart .bar:focus{outline:none}.localization-chart .bar:hover path,.localization-chart .bar:focus path{filter:brightness(1.12)}
@media print,(forced-colors:active){.localization-chart .semble{fill:url(#texture-45)}.localization-chart .prior{fill:url(#texture-135)}.localization-chart .repomap{fill:var(--ink)}.localization-chart .tooltip{opacity:1}}\n`;

export function heroSvg(data: HeroData, inlineStyles = true): string {
  const grid = [0, 25, 50, 75, 100].map(value => {
    const x = 168 + value * 4.6;
    return `<path class="grid" d="M${x} 124V454"/><text class="secondary tick" x="${x}" y="482" text-anchor="middle">${value}</text>`;
  }).join("\n");
  const legend = methods.map((method, i) => `<rect class="${method}" x="${40 + i * 190}" y="92" width="16" height="16" rx="2"/><text x="${66 + i * 190}" y="107">${labels[method]}</text>`).join("\n");
  const groups = ks.map((k, group) => {
    const top = 152 + group * 110;
    const bars = methods.map((method, row) => {
      const value = data.scores[method][`acc@${k}`];
      const width = value * 4.6;
      const y = top + row * 27;
      const label = `${labels[method]} Acc@${k}: ${pct(value)}`;
      // Square baseline, 4px rounded data end; a 27px hit area for a 16px mark.
      return `<g class="bar" tabindex="0" role="img" aria-label="${label}">
<title>${label}</title><rect x="168" y="${y - 5}" width="460" height="27" fill="transparent"/>
<text x="148" y="${y + 14}" text-anchor="end">${labels[method]}</text>
<path class="${method}" d="M168 ${y}h${Number((width - 4).toFixed(2))}q4 0 4 4v8q0 4 -4 4H168Z"/>
<text class="${method === "repomap" ? "value" : "tooltip"}" x="${Number((178 + width).toFixed(2))}" y="${y + 14}">${pct(value)}</text></g>`;
    }).join("\n");
    return `<text class="group" x="40" y="${top - 14}">Acc@${k}</text>\n${bars}`;
  }).join("\n");
  return `<svg class="localization-chart" xmlns="http://www.w3.org/2000/svg" viewBox="0 0 720 548" role="img" aria-labelledby="localization-title localization-desc" style="width:100%;max-width:720px;height:auto">
<title id="localization-title">SWE-bench Verified file localization at ${shortHead} (December 2026)</title>
<desc id="localization-desc">${data.count} issues, one issue-text search each. Acc@k counts issues where every gold fix file is among the top k files. ${methods.map(method => `${labels[method]}: ${ks.map(k => `Acc@${k} ${pct(data.scores[method][`acc@${k}`])}`).join(", ")}`).join(". ")}. Higher is better. The benchmark measured file retrieval only.</desc>
${inlineStyles ? `<style>\n${heroCss}</style>` : ""}
<defs><pattern id="texture-45" width="6" height="6" patternUnits="userSpaceOnUse" patternTransform="rotate(45)"><rect width="6" height="6" fill="var(--surface)"/><path d="M0 0V6" stroke="var(--ink)" stroke-width="2"/></pattern><pattern id="texture-135" width="6" height="6" patternUnits="userSpaceOnUse" patternTransform="rotate(135)"><rect width="6" height="6" fill="var(--surface)"/><path d="M0 0V6" stroke="var(--ink)" stroke-width="2"/></pattern></defs>
<rect width="720" height="548" rx="16" fill="var(--surface)"/>
<text x="40" y="46" font-size="27" font-weight="600">Find the files behind an issue</text>
<text class="secondary" x="40" y="75">SWE-bench Verified · ${data.count} issues · ${shortHead} · Dec 2026</text>
${legend}\n${grid}\n${groups}
<text class="secondary" x="168" y="512" font-size="17">Issues with every fix file in the top k (%)</text>
</svg>\n`;
}

export function heroCopy(data: HeroData, docs = false): string {
  const benchmarks = docs ? "/repomap/benchmarks" : "https://sylphxai.github.io/repomap/benchmarks";
  const table = methods.map(method => `<tr><th scope="row">${labels[method]}</th>${ks.map(k => `<td>${pct(data.scores[method][`acc@${k}`])}</td>`).join("")}</tr>`).join("\n");
  const headline = pct(data.scores.repomap["acc@10"]);
  const image = docs ? heroSvg(data, false) : `<img src="https://raw.githubusercontent.com/SylphxAI/repomap/main/docs/public/img/localization.svg" width="720" alt="SWE-bench Verified file retrieval. RepoMap 2.0 found every fix file in ten distinct paths on ${headline} of ${data.count} issues. Full values follow.">`;
  return `<p>One issue-text search found every fix file in the first ten distinct paths for <strong>${headline} of ${data.count} SWE-bench Verified issues</strong>, up from ${pct(data.scores.prior["acc@10"])} with v1.11.0. This measures file retrieval. It does not measure issue resolution.</p>
${image}
<details><summary>Chart data and scoring</summary>
<table><caption>SWE-bench Verified · all required files retrieved</caption><thead><tr><th scope="col">Method</th><th scope="col">Acc@1</th><th scope="col">Acc@5</th><th scope="col">Acc@10</th></tr></thead><tbody>${table}</tbody></table>
<p>We used ${data.tuningCount} separate reports for development. Verified is a historical regression suite. Each method searched each issue at its base commit. Repeated paths count once. Restricting 2.0 to ten raw hits gives 435/500.</p>
<p><a href="${benchmarks}#file-localization">Method and limitations</a> · <a href="https://github.com/SylphxAI/repomap/actions/runs/51440667035">Release replay at ${shortHead}</a> · <a href="https://github.com/SylphxAI/repomap/tree/main/bench/release-2.0">Per-issue ranks and replay code</a></p>
</details>`;
}
