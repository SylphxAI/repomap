//! File evidence for issue reports. Only reweight chunks that already passed
//! the search filters. No additional index, source reads or embedding passes.

use super::{path_match, query_words};
use crate::index::{FileEntry, Index, Role};
use crate::qterms::{path_mention, QueryTerms};
use std::collections::HashMap;

// Explicit profiles keep other tuning experiments independent. The mode
// selects no adjustment, source focus or one of two graph strengths.
// Profiles 4–6 start with the same graph as 3 and add package context,
// exact declarations or support from several independent seeds.
const DEFAULT_MODE: u8 = 3;

fn mode(config: Option<&str>) -> u8 {
    let Some(config) = config else { return DEFAULT_MODE };
    let Some((_, value)) = config.split(',').rev().filter_map(|pair| pair.split_once('=')).find(|(name, _)| name.trim() == "issue") else {
        // Line and depth probes keep the graph profile unless explicitly disabled.
        return if crate::tune::overrides_search(config) { 0 } else { DEFAULT_MODE };
    };
    value.trim().parse::<u8>().ok().filter(|&m| m <= 11).unwrap_or(0)
}

pub(super) fn rerank<T>(index: &Index, query: &str, terms: &QueryTerms, ranked: &mut [(u32, T, f32)]) {
    if ranked.len() < 2 || (query.len() <= 128 && !query.contains(['\n', '\r'])) {
        return;
    }
    let m = mode(std::env::var("REPOMAP_TUNE").ok().as_deref());
    if m != 0 {
        adjust(index, terms, ranked, m);
    }
}

#[derive(Default)]
struct Evidence {
    score: f32,
    support: f32,
    sources: u8,
    named: f32,
    multiplier: f32,
}

fn generated(file: &FileEntry) -> bool {
    // Long, minified lines and vendored bundles can score unusually well on
    // a report full of code. A report naming the file bypasses this prior.
    file.bytes > 32768 && file.bytes / u64::from(file.lines.max(1)) > 512
        || file.path.split('/').any(|part| matches!(part, "vendor" | "third_party" | "extern" | "generated"))
}

fn seed_candidate(file: &FileEntry) -> bool {
    file.role == Role::Core && file.lang.is_some() && !generated(file)
}

fn secondary(file: &FileEntry) -> bool {
    // Avoid treating every unsupported language as prose. In particular
    // a file with no syntax tree can still be an implementation.
    if matches!(file.role, Role::Doc | Role::Test | Role::Bench) || generated(file) {
        return true;
    }
    if file.lang.is_some() {
        return false;
    }
    matches!(
        file.path.rsplit_once('.').map(|(_, ext)| ext),
        Some("md" | "rst" | "txt" | "adoc" | "toml" | "ini" | "cfg" | "yaml" | "yml" | "json")
    )
}

fn wants_secondary(words: &[String]) -> bool {
    words.iter().any(|word| {
        matches!(
            word.as_str(),
            "test"
                | "tests"
                | "readme"
                | "docs"
                | "documentation"
                | "benchmark"
                | "config"
                | "configuration"
                | "settings"
                | "template"
                | "install"
                | "build"
                | "generated"
                | "vendor"
                | "packaging"
        )
    })
}

/// One-hop support from frozen high-ranking files. Reciprocal calls to the
/// same file are one vote. Avoid traversing a hub's entire neighborhood.
fn propagate(index: &Index, seed: u32, weight: f32, candidates: &mut HashMap<u32, Evidence>) {
    let mut votes = HashMap::<u32, f32>::new();
    for edges in [&index.file_in[seed as usize], &index.file_out[seed as usize]] {
        if edges.len() > 512 {
            continue;
        }
        let specificity = 1.0 / (1.0 + edges.len() as f32 / 64.0).sqrt();
        for &id in edges {
            let edge = &index.file_edges[id as usize];
            let other = if edge.to == seed { edge.from } else { edge.to };
            if !candidates.contains_key(&other) {
                continue;
            }
            let bond = match (edge.imports > 0, edge.calls) {
                (true, 1..) => 1.0,
                (true, 0) => 0.7,
                (false, 2..) => 0.65,
                (false, _) => 0.4,
            };
            let v = votes.entry(other).or_default();
            *v = v.max(bond * specificity);
        }
    }
    for (other, vote) in votes {
        if let Some(item) = candidates.get_mut(&other) {
            item.support += weight * vote;
            item.sources += 1;
        }
    }
}

/// Exact, case-sensitive declarations in the issue. Use the strongest
/// mention per file so a stack trace repeating a name adds no extra votes.
fn declarations(index: &Index, terms: &QueryTerms, candidates: &mut HashMap<u32, Evidence>) {
    for name in &terms.idents {
        let Some(ids) = index.by_name.get(name) else { continue };
        if ids.is_empty() || ids.len() > 4 {
            continue;
        }
        let in_title = terms.head.split(|c: char| !c.is_ascii_alphanumeric() && c != '_').any(|w| w == name);
        let weight = (if in_title { 1.0 } else { 0.5 }) / ids.len() as f32;
        for &id in ids {
            if let Some(item) = candidates.get_mut(&index.symbols[id as usize].file) {
                item.named = item.named.max(weight);
            }
        }
    }
}

/// Give package entry points some of their usual path penalty back when
/// several sibling implementations appear together. A top-level directory
/// and a single coincidental hit are both weak evidence.
fn package_factor(index: &Index, file: u32, seeds: &[(u32, f32)], item: &Evidence) -> f32 {
    let path = &index.files[file as usize].path;
    let Some((dir, name)) = path.rsplit_once('/') else { return 1.0 };
    let siblings = seeds.iter().filter(|&&(id, _)| file != id && crate::graph::parent_dir(&index.files[id as usize].path) == dir).count();
    if siblings >= 2 && matches!(name, "__init__.py" | "package-info.java" | "mod.rs" | "index.ts" | "index.js") {
        return if item.sources >= 2 { 1.8 } else { 1.4 };
    }
    // Avoid further rewarding files already selected as seeds. Only lift
    // a related sibling when it also passes the graph check.
    if item.sources > 0 && siblings > 0 && !seeds.iter().any(|&(id, _)| file == id) {
        return 1.0 + 0.12 * siblings.min(2) as f32;
    }
    1.0
}

/// Disconnected static bundles can dominate long pasted error messages.
/// Only lower them for code-focused queries that did not name the file.
fn asset(path: &str) -> bool {
    path.split('/').any(|part| matches!(part, "static" | "dist" | "assets" | "bundles" | "third-party")) || path.contains(".min.")
}

fn adjust<T>(index: &Index, terms: &QueryTerms, ranked: &mut [(u32, T, f32)], profile: u8) {
    let mut candidates = HashMap::<u32, Evidence>::new();
    let mut best = 0f32;
    for &(file, _, score) in ranked.iter() {
        let item = candidates.entry(file).or_default();
        item.score = item.score.max(score);
        best = best.max(score);
    }
    if !best.is_finite() || best <= 0.0 {
        return;
    }
    let mut seeds: Vec<_> = candidates
        .iter()
        .filter(|(file, item)| item.score >= 0.25 * best && seed_candidate(&index.files[**file as usize]))
        .map(|(&file, item)| (file, item.score))
        .collect();
    super::top(&mut seeds, if profile == 8 { 8 } else { 4 }, |a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    if seeds.len() < 2 {
        return;
    }
    let words = query_words(&terms.head);
    let focus = !wants_secondary(&words);
    let strength = match profile {
        2 => 0.15,
        7 => 0.9,
        3..=11 => 0.45,
        _ => 0.0,
    };
    if strength > 0.0 {
        for (pos, &(file, score)) in seeds.iter().enumerate() {
            propagate(index, file, (score / best).sqrt() / (1.0 + 0.4 * pos as f32), &mut candidates);
        }
    }
    if profile >= 4 {
        declarations(index, terms, &mut candidates);
    }
    let asset_intent = words.iter().any(|w| matches!(w.as_str(), "asset" | "assets" | "static" | "bundle" | "javascript" | "css"));
    for (&file, item) in &mut candidates {
        let f = &index.files[file as usize];
        item.multiplier = 1.0;
        if item.score == best {
            continue;
        }
        let detached_asset = profile >= 4 && !asset_intent && item.sources == 0 && item.named == 0.0 && asset(&f.path);
        if secondary(f) || detached_asset {
            if focus && (terms.paths.is_empty() || path_mention(&f.path, &terms.paths) == 0.0) {
                item.multiplier = 0.45;
            }
        } else if item.support > 0.0 || profile >= 4 {
            if item.support > 0.0 {
                // A title naming a related module adds corroboration, but never
                // promotes a file solely because of its directory or community.
                let title = if words.is_empty() { 0.0 } else { path_match(&f.path, &words) };
                item.multiplier += strength * item.support.min(1.5) * (1.0 + title);
            }
            // All profiles share the same underlying candidate list. The
            // signals below are separate experiments, never cascaded votes.
            match profile {
                4 => item.multiplier *= package_factor(index, file, &seeds, item),
                5 | 7..=11 => {
                    // Prefer exact code terms, especially declarations also
                    // called or imported by a leading candidate.
                    let boost = if item.sources > 0 { 0.65 } else { 0.35 };
                    item.multiplier *= 1.0 + boost * item.named;
                    if profile == 9 && item.sources > 0 {
                        item.multiplier *= package_factor(index, file, &seeds, item);
                    }
                    if profile == 10 && item.sources > 0 && item.named > 0.0 {
                        item.multiplier *= 1.0 + item.named;
                    }
                    if profile == 11 && item.sources >= 2 && item.named > 0.0 {
                        item.multiplier *= 1.0 + 0.25 * item.sources as f32;
                    }
                }
                6 if item.sources >= 2 => {
                    // Reward a bridge linking several high-scoring modules.
                    // Very high-degree files need stronger query evidence.
                    let degree = index.file_in[file as usize].len() + index.file_out[file as usize].len();
                    let specificity = (1.0 + degree as f32 / 64.0).sqrt().recip();
                    let support = (item.sources - 1) as f32;
                    item.multiplier *= 1.0 + 0.23 * support * specificity.max(item.named);
                }
                _ => {}
            }
            // A strict cap preserves the original first chunk, including
            // its tie-breakers, without changing the chunks within a file.
            item.multiplier = item.multiplier.min(best.next_down() / item.score.max(f32::MIN_POSITIVE));
        }
    }
    for (file, _, value) in ranked {
        let multiplier = candidates[file].multiplier;
        if multiplier != 1.0 && *value > 0.0 {
            *value = (*value * multiplier).min(best.next_down());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::BuildOptions;

    fn fixture() -> (tempfile::TempDir, Index) {
        let dir = tempfile::tempdir().unwrap();
        for (name, content) in [
            ("api.py", "from worker import serve\ndef run():\n    return serve()\n"),
            ("worker.py", "def serve():\n    return 1\n"),
            ("sample.py", "def unrelated():\n    return 2\n"),
            ("README.md", "# Running the service\n"),
        ] {
            std::fs::write(dir.path().join(name), content).unwrap();
        }
        let index = Index::build(dir.path(), &BuildOptions { use_cache: false, ..Default::default() }).unwrap();
        (dir, index)
    }

    #[test]
    fn linked_support_is_bounded_and_preserves_first_hit() {
        let (_dir, index) = fixture();
        let api = index.path_ix["api.py"];
        let worker = index.path_ix["worker.py"];
        let other = index.path_ix["sample.py"];
        let rows = [(api, (), 1.0), (other, (), 0.99), (worker, (), 0.95), (worker, (), 0.2)];
        let mut forward = rows;
        let mut reverse = rows;
        reverse.reverse();
        let q = crate::qterms::analyze("worker returns the wrong result\nwhen called through api");
        adjust(&index, &q, &mut forward, 3);
        adjust(&index, &q, &mut reverse, 3);
        reverse.reverse();
        assert_eq!(forward, reverse);
        assert_eq!(forward[0].2, 1.0);
        assert!(forward[2].2 > forward[1].2 && forward[2].2 < forward[0].2);
        assert!(forward[3].2 > rows[3].2 && forward[3].2 < forward[2].2);
    }

    #[test]
    fn explicit_auxiliary_intent_survives_and_filters_cannot_expand() {
        let (_dir, index) = fixture();
        let rows = [(index.path_ix["api.py"], (), 1.0), (index.path_ix["README.md"], (), 0.9), (index.path_ix["sample.py"], (), 0.8)];
        for query in ["fix documentation\nexample", "update the instructions\nlook at README.md"] {
            let mut copy = rows;
            adjust(&index, &crate::qterms::analyze(query), &mut copy, 1);
            assert_eq!(copy, rows);
        }
        let mut copy = rows;
        adjust(&index, &crate::qterms::analyze("unexpected return value\nwhen calling run()"), &mut copy, 1);
        assert!(copy[1].2 < copy[2].2);
        assert_eq!(copy.map(|x| x.0), rows.map(|x| x.0));
    }

    #[test]
    fn package_context_requires_corroboration() {
        let (_dir, mut index) = fixture();
        let api = index.path_ix["api.py"];
        let worker = index.path_ix["worker.py"];
        let package = index.path_ix["sample.py"];
        let evidence = Evidence { sources: 2, ..Default::default() };
        index.files[api as usize].path = "pkg/api.py".into();
        index.files[worker as usize].path = "pkg/worker.py".into();
        index.files[package as usize].path = "pkg/__init__.py".into();
        let seeds = [(api, 1.0), (worker, 0.8)];
        assert_eq!(package_factor(&index, package, &seeds, &evidence), 1.8);
        index.files[package as usize].path = "other/__init__.py".into();
        assert_eq!(package_factor(&index, package, &seeds, &evidence), 1.0);
    }

    #[test]
    fn exact_issue_declaration_support_keeps_the_best_hit() {
        let (_dir, index) = fixture();
        let api = index.path_ix["api.py"];
        let worker = index.path_ix["worker.py"];
        let other = index.path_ix["sample.py"];
        let inputs = [(api, (), 1.0), (worker, (), 0.4), (other, (), 0.9)];
        let q = crate::qterms::analyze("Calling `serve` returns the wrong value\nsteps to reproduce");
        let mut control = inputs;
        adjust(&index, &q, &mut control, 3);
        for profile in 4..=6 {
            let mut rows = inputs;
            adjust(&index, &q, &mut rows, profile);
            assert_eq!(rows[0], inputs[0]);
            assert!(rows[1].2 < rows[0].2);
            if profile == 5 {
                assert!(rows[1].2 > control[1].2);
            }
        }
    }

    #[test]
    fn bridge_votes_count_each_seed_only_once() {
        let (_dir, mut index) = fixture();
        let a = index.path_ix["api.py"];
        let b = index.path_ix["worker.py"];
        let c = index.path_ix["sample.py"];
        for (from, to) in [(b, a), (c, b)] {
            let id = index.file_edges.len() as u32;
            index.file_edges.push(crate::index::FileEdge { from, to, imports: 1, calls: 1 });
            index.file_in[to as usize].push(id);
            index.file_out[from as usize].push(id);
        }
        let mut candidates = HashMap::from([(b, Evidence::default())]);
        propagate(&index, a, 1.0, &mut candidates);
        assert_eq!(candidates[&b].sources, 1);
        propagate(&index, c, 1.0, &mut candidates);
        assert_eq!(candidates[&b].sources, 2);
        let mut rows = [(a, (), 1.0), (b, (), 0.3), (c, (), 0.95)];
        let mut control = rows;
        let q = crate::qterms::analyze("unexpected request result\nsteps to reproduce");
        adjust(&index, &q, &mut control, 3);
        adjust(&index, &q, &mut rows, 6);
        assert!(rows[1].2 > control[1].2 && rows[1].2 < 1.0);
    }

    #[test]
    fn explicit_asset_request_overrides_the_disconnected_bundle_prior() {
        let (_dir, mut index) = fixture();
        let api = index.path_ix["api.py"];
        let worker = index.path_ix["worker.py"];
        let asset = index.path_ix["sample.py"];
        index.files[asset as usize].path = "static/sample.py".into();
        let rows = [(api, (), 1.0), (worker, (), 0.9), (asset, (), 0.8)];
        for profile in 4..=6 {
            let mut code = rows;
            let mut named = rows;
            adjust(&index, &crate::qterms::analyze("unexpected output\nsteps to reproduce"), &mut code, profile);
            adjust(&index, &crate::qterms::analyze("unexpected output\nsee static/sample.py"), &mut named, profile);
            assert!(code[2].2 < rows[2].2);
            assert_eq!(named[2], rows[2]);
        }
    }

    #[test]
    fn explicit_override_controls_experiments() {
        assert_eq!(mode(None), DEFAULT_MODE);
        assert_eq!(mode(Some("wd=2")), 0);
        assert_eq!(mode(Some("wd=2,lines=1")), 0);
        assert_eq!(mode(Some("lines=1")), DEFAULT_MODE);
        assert_eq!(mode(Some("depth=0.8,flatten=1")), DEFAULT_MODE);
        assert_eq!(mode(Some("lines=1,issue=0")), 0);
        assert_eq!(mode(Some("issue=1,wd=2,issue=3")), 3);
        assert_eq!(mode(Some("issue=3,lines=1")), 3);
        assert_eq!(mode(Some("lines=0,issue=6")), 6);
        assert_eq!(mode(Some("issue=12")), 0);
        assert_eq!(mode(Some("issue=99")), 0);
    }
}
