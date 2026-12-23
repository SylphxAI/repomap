//! Recover secondary files named by distinct declarations in a report.
//! Reuse the already filtered symbol and path evidence. Never read source
//! files or add a candidate outside the original search scope.
use super::Index;
use crate::qterms::QueryTerms;
use std::collections::{BTreeMap, HashMap};

pub(super) fn rerank<T>(
    index: &Index,
    query: &str,
    terms: &QueryTerms,
    paths: &HashMap<u32, f32>,
    symbols: &[(u32, f32)],
    ranked: &mut [(u32, T, f32)],
) {
    if query.len() <= 128 && !query.contains(['\n', '\r']) {
        return;
    }
    let strength = std::env::var("REPOMAP_TUNE").ok().and_then(|s| {
        s.split(',')
            .filter_map(|part| part.split_once('='))
            .filter(|(key, _)| key.trim() == "evidence")
            .filter_map(|(_, value)| value.trim().parse::<u8>().ok())
            .next_back()
    });
    let weight = match strength {
        Some(1) => 0.18,
        Some(2) => 0.40,
        _ => return,
    };
    let Some(&(winner, _, peak)) = ranked.iter().max_by(|a, b| a.2.total_cmp(&b.2).then(b.0.cmp(&a.0))) else {
        return;
    };
    if peak <= 0.0 || !peak.is_finite() {
        return;
    }
    let title = terms.head.to_ascii_lowercase();
    let evidence = collect(
        winner,
        &title,
        symbols.iter().map(|&(id, _)| (index.names_lower[id as usize].as_str(), index.symbols[id as usize].file)),
        paths,
    );
    adjust(ranked, winner, peak, weight, &evidence);
}

fn collect<'a>(winner: u32, title: &str, symbols: impl Iterator<Item = (&'a str, u32)>, paths: &HashMap<u32, f32>) -> HashMap<u32, f32> {
    // Each distinct name votes at most once, regardless of overloads.
    // Discard homonyms and names already explained by the winning file.
    // Ordered traversal keeps floating point additions reproducible.
    let mut declarations = BTreeMap::new();
    for (name, file) in symbols {
        if name.len() < 4 || name.starts_with("__") {
            continue;
        }
        let owner = declarations.entry(name).or_insert(Some(file));
        if *owner != Some(file) {
            *owner = None;
        }
    }
    let mut support = HashMap::new();
    for (name, owner) in declarations {
        let Some(file) = owner else { continue };
        if file == winner {
            continue;
        }
        let in_title = title.split(|c: char| !c.is_alphanumeric() && c != '_').any(|s| s == name);
        *support.entry(file).or_insert(0.0) += if in_title { 1.25 } else { 0.65 };
    }
    // Avoid treating a long stack trace as a list of requested files.
    // Bare names are ambiguous; full paths and modules carry more evidence.
    if paths.len() <= 4 {
        for (&file, &score) in paths {
            if file != winner && score >= 0.8 {
                *support.entry(file).or_insert(0.0) += score;
            }
        }
    }
    support
}

fn adjust<T>(ranked: &mut [(u32, T, f32)], winner: u32, peak: f32, weight: f32, support: &HashMap<u32, f32>) {
    if support.is_empty() {
        return;
    }
    for (file, _, score) in ranked {
        if *file != winner && *score > 0.0 && *score < peak {
            if let Some(&value) = support.get(file) {
                *score = (*score * (1.0 + weight * value.min(1.5))).min(peak.next_down());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn independent_names_count_once_and_homonyms_abstain() {
        let symbols = [("render", 0), ("save", 1), ("save", 1), ("lookup", 2), ("lookup", 3), ("load", 4)];
        let paths = HashMap::from([(4, 0.8), (5, 0.5)]);
        let scores = collect(0, "save the payload", symbols.into_iter(), &paths);
        assert_eq!(scores.len(), 2);
        assert_eq!(scores[&1], 1.25);
        assert_eq!(scores[&4], 0.65 + 0.8);
    }

    #[test]
    fn additional_evidence_can_lift_a_runner_up_but_never_replace_the_winner() {
        let mut rows = [(2, (), 0.99), (1, (), 1.0), (3, (), 0.95), (4, (), 0.0)];
        adjust(&mut rows, 1, 1.0, 0.4, &HashMap::from([(3, 2.0), (4, 1.0)]));
        assert!(rows[2].2 > rows[0].2 && rows[2].2 < rows[1].2);
        assert_eq!(rows[3].2, 0.0);
    }
}
