//! File evidence for issue reports. Only reweight chunks that already passed
//! the search filters. No additional index, source reads or embedding passes.

use super::{path_match, query_words};
use crate::index::{FileEntry, Index, Role};
use crate::qterms::{path_mention, QueryTerms};
use std::collections::HashMap;

// Explicit profiles keep other tuning experiments independent. The mode
// selects no adjustment, source focus, or one of two graph strengths.
const DEFAULT_MODE: u8 = 0;

fn mode(config: Option<&str>) -> u8 {
    let Some(config) = config else { return DEFAULT_MODE };
    config
        .split(',')
        .rev()
        .filter_map(|pair| pair.split_once('='))
        .find(|(name, _)| name.trim() == "issue")
        .and_then(|(_, value)| value.trim().parse::<u8>().ok())
        .filter(|&m| m <= 3)
        .unwrap_or(0)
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
        }
    }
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
    super::top(&mut seeds, 4, |a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    if seeds.len() < 2 {
        return;
    }
    let words = query_words(&terms.head);
    let focus = !wants_secondary(&words);
    let strength = match profile {
        2 => 0.15,
        3 => 0.45,
        _ => 0.0,
    };
    if strength > 0.0 {
        for (pos, &(file, score)) in seeds.iter().enumerate() {
            propagate(index, file, (score / best).sqrt() / (1.0 + 0.4 * pos as f32), &mut candidates);
        }
    }
    for (&file, item) in &mut candidates {
        let f = &index.files[file as usize];
        item.multiplier = 1.0;
        if item.score == best {
            continue;
        }
        if secondary(f) {
            if focus && (terms.paths.is_empty() || path_mention(&f.path, &terms.paths) == 0.0) {
                item.multiplier = 0.45;
            }
        } else if item.support > 0.0 {
            // A title naming a related module adds corroboration, but never
            // promotes a file solely because of its directory or community.
            let title = if words.is_empty() { 0.0 } else { path_match(&f.path, &words) };
            item.multiplier += strength * item.support.min(1.5) * (1.0 + title);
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
    fn explicit_override_controls_experiments() {
        assert_eq!(mode(None), DEFAULT_MODE);
        assert_eq!(mode(Some("wd=2")), 0);
        assert_eq!(mode(Some("issue=1,wd=2,issue=3")), 3);
        assert_eq!(mode(Some("issue=99")), 0);
    }
}
