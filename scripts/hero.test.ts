import { test, expect } from "bun:test";
import { readFileSync, mkdtempSync, mkdirSync, writeFileSync, rmSync } from "node:fs";
import { join } from "node:path";
import { readHeroData, heroSvg, heroCopy, heroCss } from "./hero";

const root = join(import.meta.dirname, "..");
const data = readHeroData(root);

test("chart metrics agree with all raw Verified gold-file ranks", () => {
  expect(data.count).toBe(500);
  expect(data.tuningCount).toBe(300);
  for (const [method, values] of Object.entries({
    repomap: [53.6, 80.6, 87.4], prior: [48.8, 76.2, 84.6], semble: [34.6, 63.0, 72.4],
  })) {
    expect([1, 5, 10].map(k => data.scores[method][`acc@${k}`])).toEqual(values);
  }
});

test("SVG labels, legend and tooltip values do not depend on color", () => {
  const svg = heroSvg(data);
  expect(svg).toContain('aria-labelledby="localization-title localization-desc"');
  expect(svg.match(/class="bar"/g)).toHaveLength(9);
  expect(svg.match(/tabindex="0"/g)).toHaveLength(9);
  expect(svg.match(/class="value"/g)).toHaveLength(3);
  expect(svg).toContain(".bar:focus .tooltip");
  expect(svg).toContain("forced-colors:active");
  expect(svg).toContain("rotate(45)");
  expect(svg).toContain("rotate(135)");
  expect(svg).not.toContain("<script");
  for (const [method, label] of Object.entries({ repomap: "RepoMap 2.0", prior: "v1.11.0", semble: "Semble" })) {
    for (const k of [1, 5, 10]) expect(svg).toContain(`${label} Acc@${k}: ${data.scores[method][`acc@${k}`].toFixed(1)}%`);
  }
});

test("both copy surfaces include table, evaluation protocol and retrieval limitation", () => {
  for (const docs of [false, true]) {
    const copy = heroCopy(data, docs);
    expect(copy).toContain("<caption>");
    expect(copy).toContain("scope=\"row\"");
    for (const text of ["300 separate reports", "historical regression suite", "87.4%", "84.6%",
      "72.4%", "435/500", "does not measure issue resolution", "640456a", "51440667035"]) {
      expect(copy).toContain(text);
    }
  }
});

test("committed chart and copy are byte-for-byte generated from their sources", () => {
  expect(readFileSync(join(root, "docs/public/img/localization.svg"), "utf8")).toBe(heroSvg(data));
  for (const file of ["README.md", "docs/index.md"]) {
    const current = readFileSync(join(root, file), "utf8");
    const body = current.split("<!-- localization-hero:start -->\n")[1].split("\n<!-- localization-hero:end -->")[0];
    expect(body).toBe(heroCopy(data, file.startsWith("docs/")));
  }
});

test("docs import the shared generated CSS instead of Vue-stripped inline styles", () => {
  expect(heroSvg(data)).toContain(`<style>\n${heroCss}</style>`);
  expect(heroSvg(data, false)).not.toContain("<style>");
  expect(heroCopy(data, true)).not.toContain("<style>");
  expect(readFileSync(join(root, "docs/.vitepress/theme/localization.css"), "utf8")).toBe(heroCss);
  expect(readFileSync(join(root, "docs/.vitepress/theme/index.ts"), "utf8")).toContain("import './localization.css'");
  expect(heroCss).toContain(".dark .localization-chart");
});

test("release chart rejects duplicate issues and changed ranks", () => {
  const dir = mkdtempSync(join(root, ".hero-test-"));
  try {
    for (const folder of ["localization", "release-2.0"]) mkdirSync(join(dir, "bench", folder), { recursive: true });
    for (const file of ["manifest.json", "manifest-tune.json"]) {
      const name = "bench/localization/" + file;
      writeFileSync(join(dir, name), readFileSync(join(root, name)));
    }
    const path = "bench/release-2.0/verified.jsonl";
    const lines = readFileSync(join(root, path), "utf8").trim().split("\n");
    const row = JSON.parse(lines[0]);
    row.repomap.ranks = [2];
    lines[0] = JSON.stringify(row);
    writeFileSync(join(dir, path), lines.join("\n") + "\n");
    expect(() => readHeroData(dir)).toThrow("Unexpected score data");
    lines[0] = lines[1];
    writeFileSync(join(dir, path), lines.join("\n") + "\n");
    expect(() => readHeroData(dir)).toThrow("Duplicate");
  } finally {
    rmSync(dir, { recursive: true });
  }
});
