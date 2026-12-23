---
layout: home
title: RepoMap 2.0.0
titleTemplate: "RepoMap 2.0.0 | Local code intelligence for AI agents"
hero:
  name: RepoMap 2.0
  text: Share one index. Check each edit.
  tagline: "Local code intelligence for AI agents. Share snapshots, pinpoint edits and check callers before CI."
  image:
    src: /logo.svg
    alt: ""
  actions:
    - theme: brand
      text: Get started
      link: /guide/quickstart
    - theme: alt
      text: Live demo
      link: /demo
    - theme: alt
      text: Release 2.0.0
      link: https://github.com/SylphxAI/repomap/releases/tag/v2.0.0
install: npx -y @sylphx/repomap setup
proof:
  - value: "89.7% less"
    label: Private memory across 64 Django processes vs v1.11
    link: /benchmarks#systems
  - value: "19 ms"
    label: First local query after snapshot export
    link: /benchmarks#systems
  - value: "87.4%"
    label: All fix files in ten paths on SWE-bench Verified
    link: /benchmarks#file-localization
media:
  kind: video
  src: /img/demo.mp4
  poster: /img/hero-excalidraw.webp
  alt: "repomap demo: the map of excalidraw, search, a symbol's code and callers, then the impact of changing it"
  caption: "Excalidraw walkthrough: find a symbol, inspect its code and callers, then see what depends on its file."
  link: /demo
  linkText: Try it live →
features:
  - title: Share an index across agents
    details: Mount one immutable snapshot in separate checkouts. Processes share mapped pages and apply their own changes locally.
    link: /guide/snapshots
    linkText: Publish and mount a snapshot
  - title: Start with a change brief
    details: Ask for a task in plain language. Get definitions, callers and likely tests within a budget. Send back anchors to skip unchanged code.
    link: /guide/surgery
    linkText: Try a two-file change
  - title: Check the callers
    details: Preview a definition replacement in the CLI. Catch supported argument mismatches before CI and select tests for your diff.
    link: /reference/cli
    linkText: Read the CLI reference
---

## What changed in 2.0.0

A developer can trace a call from a failing test. A team can start 64 independent processes from one index. Both use the same local Rust binary, without a database server or API key.

[Connect an editor](/guide/setup) · [Six read-only MCP tools](/reference/tools) · [Upgrade from 1.x](/guide/migrate)

## Can it find every affected file?

<!-- localization-hero:start -->
<p>One issue-text search found every fix file in the first ten distinct paths for <strong>87.4% of 500 SWE-bench Verified issues</strong>, up from 84.6% with v1.11.0. This measures file retrieval. It does not measure issue resolution.</p>
<svg class="localization-chart" xmlns="http://www.w3.org/2000/svg" viewBox="0 0 720 548" role="img" aria-labelledby="localization-title localization-desc" style="width:100%;max-width:720px;height:auto">
<title id="localization-title">SWE-bench Verified file localization at 640456a (December 2026)</title>
<desc id="localization-desc">500 issues, one issue-text search each. Acc@k counts issues where every gold fix file is among the top k files. RepoMap 2.0: Acc@1 53.6%, Acc@5 80.6%, Acc@10 87.4%. v1.11.0: Acc@1 48.8%, Acc@5 76.2%, Acc@10 84.6%. Semble: Acc@1 34.6%, Acc@5 63.0%, Acc@10 72.4%. Higher is better. The benchmark measured file retrieval only.</desc>

<defs><pattern id="texture-45" width="6" height="6" patternUnits="userSpaceOnUse" patternTransform="rotate(45)"><rect width="6" height="6" fill="var(--surface)"/><path d="M0 0V6" stroke="var(--ink)" stroke-width="2"/></pattern><pattern id="texture-135" width="6" height="6" patternUnits="userSpaceOnUse" patternTransform="rotate(135)"><rect width="6" height="6" fill="var(--surface)"/><path d="M0 0V6" stroke="var(--ink)" stroke-width="2"/></pattern></defs>
<rect width="720" height="548" rx="16" fill="var(--surface)"/>
<text x="40" y="46" font-size="27" font-weight="600">Find the files behind an issue</text>
<text class="secondary" x="40" y="75">SWE-bench Verified · 500 issues · 640456a · Dec 2026</text>
<rect class="repomap" x="40" y="92" width="16" height="16" rx="2"/><text x="66" y="107">RepoMap 2.0</text>
<rect class="prior" x="230" y="92" width="16" height="16" rx="2"/><text x="256" y="107">v1.11.0</text>
<rect class="semble" x="420" y="92" width="16" height="16" rx="2"/><text x="446" y="107">Semble</text>
<path class="grid" d="M168 124V454"/><text class="secondary tick" x="168" y="482" text-anchor="middle">0</text>
<path class="grid" d="M283 124V454"/><text class="secondary tick" x="283" y="482" text-anchor="middle">25</text>
<path class="grid" d="M398 124V454"/><text class="secondary tick" x="398" y="482" text-anchor="middle">50</text>
<path class="grid" d="M513 124V454"/><text class="secondary tick" x="513" y="482" text-anchor="middle">75</text>
<path class="grid" d="M628 124V454"/><text class="secondary tick" x="628" y="482" text-anchor="middle">100</text>
<text class="group" x="40" y="138">Acc@1</text>
<g class="bar" tabindex="0" role="img" aria-label="RepoMap 2.0 Acc@1: 53.6%">
<title>RepoMap 2.0 Acc@1: 53.6%</title><rect x="168" y="147" width="460" height="27" fill="transparent"/>
<text x="148" y="166" text-anchor="end">RepoMap 2.0</text>
<path class="repomap" d="M168 152h242.56q4 0 4 4v8q0 4 -4 4H168Z"/>
<text class="value" x="424.56" y="166">53.6%</text></g>
<g class="bar" tabindex="0" role="img" aria-label="v1.11.0 Acc@1: 48.8%">
<title>v1.11.0 Acc@1: 48.8%</title><rect x="168" y="174" width="460" height="27" fill="transparent"/>
<text x="148" y="193" text-anchor="end">v1.11.0</text>
<path class="prior" d="M168 179h220.48q4 0 4 4v8q0 4 -4 4H168Z"/>
<text class="tooltip" x="402.48" y="193">48.8%</text></g>
<g class="bar" tabindex="0" role="img" aria-label="Semble Acc@1: 34.6%">
<title>Semble Acc@1: 34.6%</title><rect x="168" y="201" width="460" height="27" fill="transparent"/>
<text x="148" y="220" text-anchor="end">Semble</text>
<path class="semble" d="M168 206h155.16q4 0 4 4v8q0 4 -4 4H168Z"/>
<text class="tooltip" x="337.16" y="220">34.6%</text></g>
<text class="group" x="40" y="248">Acc@5</text>
<g class="bar" tabindex="0" role="img" aria-label="RepoMap 2.0 Acc@5: 80.6%">
<title>RepoMap 2.0 Acc@5: 80.6%</title><rect x="168" y="257" width="460" height="27" fill="transparent"/>
<text x="148" y="276" text-anchor="end">RepoMap 2.0</text>
<path class="repomap" d="M168 262h366.76q4 0 4 4v8q0 4 -4 4H168Z"/>
<text class="value" x="548.76" y="276">80.6%</text></g>
<g class="bar" tabindex="0" role="img" aria-label="v1.11.0 Acc@5: 76.2%">
<title>v1.11.0 Acc@5: 76.2%</title><rect x="168" y="284" width="460" height="27" fill="transparent"/>
<text x="148" y="303" text-anchor="end">v1.11.0</text>
<path class="prior" d="M168 289h346.52q4 0 4 4v8q0 4 -4 4H168Z"/>
<text class="tooltip" x="528.52" y="303">76.2%</text></g>
<g class="bar" tabindex="0" role="img" aria-label="Semble Acc@5: 63.0%">
<title>Semble Acc@5: 63.0%</title><rect x="168" y="311" width="460" height="27" fill="transparent"/>
<text x="148" y="330" text-anchor="end">Semble</text>
<path class="semble" d="M168 316h285.8q4 0 4 4v8q0 4 -4 4H168Z"/>
<text class="tooltip" x="467.8" y="330">63.0%</text></g>
<text class="group" x="40" y="358">Acc@10</text>
<g class="bar" tabindex="0" role="img" aria-label="RepoMap 2.0 Acc@10: 87.4%">
<title>RepoMap 2.0 Acc@10: 87.4%</title><rect x="168" y="367" width="460" height="27" fill="transparent"/>
<text x="148" y="386" text-anchor="end">RepoMap 2.0</text>
<path class="repomap" d="M168 372h398.04q4 0 4 4v8q0 4 -4 4H168Z"/>
<text class="value" x="580.04" y="386">87.4%</text></g>
<g class="bar" tabindex="0" role="img" aria-label="v1.11.0 Acc@10: 84.6%">
<title>v1.11.0 Acc@10: 84.6%</title><rect x="168" y="394" width="460" height="27" fill="transparent"/>
<text x="148" y="413" text-anchor="end">v1.11.0</text>
<path class="prior" d="M168 399h385.16q4 0 4 4v8q0 4 -4 4H168Z"/>
<text class="tooltip" x="567.16" y="413">84.6%</text></g>
<g class="bar" tabindex="0" role="img" aria-label="Semble Acc@10: 72.4%">
<title>Semble Acc@10: 72.4%</title><rect x="168" y="421" width="460" height="27" fill="transparent"/>
<text x="148" y="440" text-anchor="end">Semble</text>
<path class="semble" d="M168 426h329.04q4 0 4 4v8q0 4 -4 4H168Z"/>
<text class="tooltip" x="511.04" y="440">72.4%</text></g>
<text class="secondary" x="168" y="512" font-size="17">Issues with every fix file in the top k (%)</text>
</svg>

<details><summary>Chart data and scoring</summary>
<table><caption>SWE-bench Verified · all required files retrieved</caption><thead><tr><th scope="col">Method</th><th scope="col">Acc@1</th><th scope="col">Acc@5</th><th scope="col">Acc@10</th></tr></thead><tbody><tr><th scope="row">RepoMap 2.0</th><td>53.6%</td><td>80.6%</td><td>87.4%</td></tr>
<tr><th scope="row">v1.11.0</th><td>48.8%</td><td>76.2%</td><td>84.6%</td></tr>
<tr><th scope="row">Semble</th><td>34.6%</td><td>63.0%</td><td>72.4%</td></tr></tbody></table>
<p>We used 300 separate reports for development. Verified is a historical regression suite. Each method searched each issue at its base commit. Repeated paths count once. Restricting 2.0 to ten raw hits gives 435/500.</p>
<p><a href="/repomap/benchmarks#file-localization">Method and limitations</a> · <a href="https://github.com/SylphxAI/repomap/actions/runs/51440667035">Release replay at 640456a</a> · <a href="https://github.com/SylphxAI/repomap/tree/main/bench/release-2.0">Per-issue ranks and replay code</a></p>
</details>
<!-- localization-hero:end -->

## How did it do on new repositories?

In [Study D](/benchmarks#study-d), RepoMap 2.0.0 overlapped edited lines on **56 of 120** tasks, compared with 52 for v1.11.0, 49 for Semble and 13 for SpannerCG. Semble found more complete file sets. SpannerCG matched more exact edit intervals.

[Compare tools](/compare) · [Inspect the agent experiment](/benchmarks#agent-editing) · [Recompute the results](/benchmarks#reproduce)
