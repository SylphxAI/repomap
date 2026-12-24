//! Report evidence within a file. Exchange whole candidates, leaving every
//! (file, score) slot for the final global top-k selection unchanged.

use super::{query_words, Cand, Index};
use crate::index::Symbol;
use crate::qterms::QueryTerms;
use regex::Regex;
use std::collections::HashSet;
use std::sync::LazyLock;

type Row<'a> = (u32, Cand<'a>, f32);

pub(super) struct Location {
    path: String,
    pub(super) line: u32,
}

impl Location {
    pub(super) fn matches(&self, path: &str) -> bool {
        // Checkout paths and URLs may have a prefix. Require a component
        // boundary so that e.g. "notpkg/api.py" cannot match "pkg/api.py".
        let (long, short) = if self.path.len() >= path.len() { (self.path.as_str(), path) } else { (path, self.path.as_str()) };
        long.strip_suffix(short).is_some_and(|prefix| prefix.is_empty() || prefix.ends_with('/'))
    }
}

pub(super) fn locations(query: &str) -> Vec<Location> {
    static POSITION: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"(?:File ["']([^"'\r\n]+)["'],\s*line\s+|([a-zA-Z0-9_./@+\\-]+\.[a-zA-Z0-9]+)(?::|#L))([0-9]+)\b"#).unwrap()
    });
    if !query.contains([':', '#']) && !query.contains("File ") {
        return Vec::new();
    }
    POSITION
        .captures_iter(query)
        .take(64)
        .filter_map(|caps| {
            let line = caps[3].parse().ok()?;
            let path = caps.get(1).or_else(|| caps.get(2))?.as_str().replace('\\', "/");
            (line > 0).then(|| Location { path: path.trim_start_matches("./").to_owned(), line })
        })
        .collect()
}

#[derive(Default)]
struct Names<'a> {
    title: HashSet<&'a str>,
    code: HashSet<&'a str>,
}

impl<'a> Names<'a> {
    fn new(query: &'a str, terms: &'a QueryTerms) -> Self {
        let separator = |c: char| !c.is_ascii_alphanumeric() && c != '_';
        let title = terms.head.split(separator).filter(|w| w.len() >= 3).collect();
        // Calls catch lowercase names that would be ambiguous in ordinary prose.
        let calls = query.match_indices('(').take(64).filter_map(|(pos, _)| query[..pos].rsplit(separator).next()).filter(|w| w.len() >= 3);
        let code = terms.idents.iter().map(String::as_str).chain(calls).collect();
        Self { title, code }
    }

    fn bonus(&self, s: &Symbol) -> f32 {
        let name = s.name.as_str();
        let owner = s.owner.as_deref().is_some_and(|o| self.title.contains(o) || self.code.contains(o));
        if self.code.contains(name) {
            let focus = if self.title.contains(name) { 0.45 } else { 0.15 };
            focus + if owner { 0.15 } else { 0.0 }
        } else {
            0.0
        }
    }
}

// Input is grouped best-first by file before global selection. Use a stable
// insertion sort on the few candidates in each run, reusing scratch space.
fn reorder(rows: &mut [Row], weights: &mut Vec<f32>, bonus: impl Fn(&Cand) -> f32) {
    let scale = rows[0].1.score;
    weights.clear();
    for i in 0..rows.len() {
        let c = &rows[i].1;
        weights.push(c.score + scale * bonus(c));
        let mut j = i;
        while j > 0 && weights[j] > weights[j - 1] {
            weights.swap(j, j - 1);
            let (left, right) = rows.split_at_mut(j);
            std::mem::swap(&mut left[j - 1].1, &mut right[0].1);
            j -= 1;
        }
    }
}

pub(super) fn rerank(index: &Index, query: &str, terms: &QueryTerms, ranked: &mut [Row], profile: u8) {
    if profile == 0 || ranked.len() < 2 || (query.len() <= 128 && !query.contains(['\n', '\r'])) {
        return;
    }
    let positions = locations(query);
    if profile == 1 && positions.is_empty() {
        return;
    }
    // A known repository-relative path wins over its shorter namesakes.
    // Only unrecognized references need the suffix heuristic.
    let targets: Vec<_> = positions.iter().map(|p| (p, index.path_ix.get(&p.path).copied())).collect();
    let names = (profile >= 2).then(|| Names::new(query, terms));
    let title = if profile >= 3 { query_words(&terms.head) } else { Vec::new() };
    let mut lines = Vec::new();
    let mut weights = Vec::new();
    for rows in ranked.chunk_by_mut(|a, b| a.0 == b.0) {
        if rows.len() < 2 {
            continue;
        }
        let path = &index.files[rows[0].0 as usize].path;
        lines.clear();
        lines.extend(targets.iter().filter_map(|(p, explicit)| {
            let matches = match explicit {
                Some(id) => *id == rows[0].0,
                None => p.matches(path),
            };
            matches.then_some(p.line)
        }));
        if profile == 1 && lines.is_empty() {
            continue;
        }
        reorder(rows, &mut weights, |c| {
            let mut bonus = if lines.iter().any(|line| (c.start..=c.end).contains(line)) { 2.0 } else { 0.0 };
            if let (Some(names), Some(id)) = (&names, c.sym) {
                let s = &index.symbols[id as usize];
                // A class header can match its name while containing none of
                // the methods discussed in the report.
                if s.kind.is_container() && s.end > c.end {
                    if profile >= 3 {
                        bonus -= 0.2;
                    }
                } else {
                    bonus += names.bonus(s);
                }
            }
            if !title.is_empty() {
                bonus += 0.07 * c.matched.iter().filter(|w| title.contains(w)).take(4).count() as f32;
            }
            bonus
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locations_require_a_path_and_line_in_the_same_reference() {
        let refs = locations("File \"/tmp/pkg/api.py\", line 23, in start\nsee src/main.rs:9:12, lib.js#L50-L52\nline 27 or lib.js:0");
        assert_eq!(refs.len(), 3);
        assert!(refs[0].matches("pkg/api.py"));
        assert!(!refs[0].matches("kg/api.py"));
        assert!(!refs[0].matches("other/api.py"));
        assert_eq!(refs[0].line, 23);
        assert!(refs[1].matches("src/main.rs"));
        assert_eq!(refs[1].line, 9);
        assert!(refs[2].matches("web/lib.js"));
        assert_eq!(refs[2].line, 50);
    }

    #[test]
    fn reports_promote_a_frame_without_changing_short_searches() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(tmp.path().join("api.py"), "def parseInput(): return 1\ndef fallback(): return 2\n").unwrap();
        let mut index = Index::build(tmp.path(), &crate::BuildOptions { use_cache: false, ..Default::default() }).unwrap();
        index.dense = crate::semantic::Dense::default();
        let query = "parseInput() fails in api.py\nsee api.py:2";
        let opts = crate::SearchOptions::default();
        let short = "parseInput() fails in api.py";
        let before = index.search(short, &opts);
        let report = index.search(query, &opts);
        let after = index.search(short, &opts);
        assert_eq!(before.hits[0].start, 1);
        assert_eq!(report.hits[0].start, 2);
        assert_eq!(before.hits[0].file, report.hits[0].file);
        assert_eq!(serde_json::to_value(before).unwrap(), serde_json::to_value(after).unwrap());
    }

    #[test]
    fn qualified_position_only_promotes_the_named_file() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::create_dir(tmp.path().join("pkg")).unwrap();
        for name in ["api.py", "pkg/api.py"] {
            std::fs::write(tmp.path().join(name), "def first(): pass\ndef second(): pass\n").unwrap();
        }
        let index = Index::build(tmp.path(), &crate::BuildOptions { use_cache: false, ..Default::default() }).unwrap();
        let mut rows = Vec::new();
        for name in ["api.py", "pkg/api.py"] {
            for start in [1, 2] {
                let score = 1.0 / start as f32;
                rows.push((index.path_ix[name], Cand { start, end: start, score, sym: None, matched: &[] }, score));
            }
        }
        let query = "Failure in request handling\nsee pkg/api.py:2";
        rerank(&index, query, &crate::qterms::analyze(query), &mut rows, 1);
        assert_eq!(rows.iter().map(|row| row.1.start).collect::<Vec<_>>(), [1, 2, 2, 1]);
    }

    #[test]
    fn lower_case_calls_are_distinguished_from_prose() {
        let query = "Reader.parse() should preserve spacing\nThe parser returns empty data.";
        let terms = crate::qterms::analyze(query);
        let names = Names::new(query, &terms);
        assert!(names.code.contains("parse"));
        assert!(!names.code.contains("parser"));
        assert!(!names.code.contains("preserve"));
    }

    #[test]
    fn promotion_from_last_preserves_slots_and_candidate_metadata() {
        let labels: Vec<_> = (1..=6).map(|i| i.to_string()).collect();
        let labels: Vec<_> = labels.iter().collect();
        let mut rows: Vec<Row> = (1..=6u32)
            .map(|i| {
                (
                    12,
                    Cand {
                        start: i * 10,
                        end: i * 10 + 4,
                        score: 1.0 / i as f32,
                        sym: Some(i),
                        matched: std::slice::from_ref(&labels[i as usize - 1]),
                    },
                    10.0 - i as f32,
                )
            })
            .collect();
        let slots = |rows: &[Row]| rows.iter().map(|r| (r.0, r.2.to_bits())).collect::<Vec<_>>();
        let before = slots(&rows);
        reorder(&mut rows, &mut Vec::new(), |c| if (c.start..=c.end).contains(&64) { 2.0 } else { 0.0 });
        assert_eq!(slots(&rows), before);
        assert_eq!(rows.iter().map(|r| r.1.start).collect::<Vec<_>>(), [60, 10, 20, 30, 40, 50]);
        for (_, c, _) in rows {
            let i = c.sym.unwrap();
            assert_eq!((c.start, c.end), (i * 10, i * 10 + 4));
            assert_eq!(c.matched, [&i.to_string()]);
        }
    }
}
