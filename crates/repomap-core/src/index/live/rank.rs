//! IDF-weighted field matching with dense similarity and one hop of
//! query-dependent graph support. Lexical fingerprints are only for ranking;
//! graph ownership and buffer identity always use the full key.
use super::{LiveHit, LiveIndex, LiveResult, Relation, Role};
use crate::{
    parse::FileFacts,
    qterms,
    tokenize::{path_terms, tokenize},
};
use mcp_kit::embed;
use std::collections::{hash_map::DefaultHasher, HashMap};
use std::hash::{Hash, Hasher};

fn key(word: &str) -> u64 {
    let mut hash = DefaultHasher::new();
    word.hash(&mut hash);
    hash.finish()
}

// The walker caps text at one million bytes, so all source lines fit in
// twenty bits. One posting per term per file, including the best anchor.
const LINE: u32 = (1 << 20) - 1;
const PATH: u32 = 1 << 28;
const STEM: u32 = 1 << 29;
const DEFINITION: u32 = 1 << 30;
const EXACT: u32 = 1 << 31;

pub(super) struct Posting {
    pub(super) key: u64,
    pub(super) file: u32,
    evidence: u32,
}

pub(super) fn index(file: u32, path: &str, src: &str, facts: &FileFacts, out: &mut Vec<Posting>) {
    let mut terms = HashMap::<u64, u32>::new();
    for (i, line) in src.lines().enumerate() {
        for word in tokenize(line) {
            let entry = terms.entry(key(&word)).or_insert(i as u32 + 1);
            if *entry >> 20 < 255 {
                *entry += 1 << 20;
            }
        }
    }
    for s in &facts.symbols {
        for word in tokenize(&s.name) {
            let entry = terms.entry(key(&word)).or_default();
            let flag = if word.eq_ignore_ascii_case(&s.name) { EXACT | DEFINITION } else { DEFINITION };
            if *entry & (EXACT | DEFINITION) < flag {
                *entry = (*entry & !LINE) | s.start | flag;
            }
        }
    }
    for (value, flag) in [(path, PATH), (path.rsplit('/').next().unwrap_or(path), STEM)] {
        for word in path_terms(value) {
            *terms.entry(key(&word)).or_insert(1) |= flag;
        }
    }
    out.extend(terms.into_iter().map(|(key, evidence)| Posting { key, file, evidence }));
}

fn evidence(pair: u32) -> f32 {
    f32::from_bits(crate::kernels::live_evidence(pair.into()) as u32)
}

fn list(postings: &[Posting], term: u64) -> &[Posting] {
    let row = &postings[postings.partition_point(|p| p.key < term)..];
    &row[..row.partition_point(|p| p.key == term)]
}

#[derive(Default, Clone)]
struct Score {
    lexical: f32,
    anchor: f32,
    start: u32,
    total: f32,
    support: f32,
}

fn top(scores: &[Score], n: usize) -> Vec<usize> {
    let mut order: Vec<_> = (0..scores.len()).filter(|&i| scores[i].total > 0.).collect();
    let by_score = |&a: &usize, &b: &usize| scores[b].total.total_cmp(&scores[a].total).then(a.cmp(&b));
    if n < order.len() {
        order.select_nth_unstable_by(n, by_score);
        order.truncate(n);
    }
    order.sort_unstable_by(by_score);
    order
}

// RE#-style reverse derivatives specialized to the live path language:
// (^|/)(tail_1|...|tail_n)$ on the full name or stem. Each state is the
// union of remaining prefixes after consuming a common suffix. No restart
// or allocation per file; fan-out is bounded by analyze's 24 mentions.
#[derive(Default)]
struct State {
    next: Vec<(u8, usize)>,
    accepts: bool,
}

struct PathTails(Vec<State>);

impl PathTails {
    fn new(paths: &[String]) -> Self {
        let mut states = Vec::new();
        if !paths.is_empty() {
            states.push(State::default());
        }
        for path in paths {
            let mut at = 0;
            for b in path.bytes().rev() {
                at = match states[at].next.iter().find(|e| e.0 == b) {
                    Some(&(_, id)) => id,
                    None => {
                        let id = states.len();
                        states[at].next.push((b, id));
                        states.push(State::default());
                        id
                    }
                };
            }
            states[at].accepts = true;
        }
        Self(states)
    }

    fn accepts(&self, path: &str) -> bool {
        let mut state = &self.0[0];
        for b in path.bytes().rev() {
            if state.accepts && b == b'/' {
                return true;
            }
            let key = b.to_ascii_lowercase();
            let Some(&(_, id)) = state.next.iter().find(|e| e.0 == key) else { return false };
            state = &self.0[id];
        }
        state.accepts
    }

    fn matches(&self, path: &str) -> bool {
        !self.0.is_empty() && (self.accepts(path) || path.rsplit_once('.').is_some_and(|(stem, _)| self.accepts(stem)))
    }
}

impl LiveIndex {
    pub(super) fn rank(&self, query: &str, limit: usize, edited: Option<u32>, edits: &[Posting]) -> LiveResult {
        let q = qterms::analyze(query);
        let mut words = std::collections::BTreeMap::<String, f32>::new();
        for (text, weight) in [(query, 1.), (q.head.as_str(), 1.6), (q.code.as_str(), 2.)] {
            for word in tokenize(text) {
                words.insert(word, weight);
            }
        }
        let tests = words.keys().any(|w| matches!(w.as_str(), "test" | "tests" | "spec" | "testing"));
        let docs = words.keys().any(|w| matches!(w.as_str(), "doc" | "docs" | "documentation" | "readme"));
        let mentions = PathTails::new(&q.paths);
        let mut scores = vec![Score::default(); self.files.len()];
        for (word, weight) in words {
            let hash = key(&word);
            let base = list(&self.terms, hash);
            let delta = list(edits, hash);
            // One row per (term, file). Splice around the old row once, even
            // if the replacement no longer contains this term.
            let (left, right) = match edited.and_then(|id| base.binary_search_by_key(&id, |p| p.file).ok()) {
                Some(i) => (&base[..i], &base[i + 1..]),
                None => (base, &[][..]),
            };
            let df = left.len() + right.len() + delta.len();
            let idf = ((self.files.len() as f32 + 1.) / (df as f32 + 0.5)).ln();
            for p in left.iter().chain(right).chain(delta) {
                let flags = p.evidence;
                let tf = ((flags >> 20) & 255) as f32;
                let length = self.files[p.file as usize].lines as f32;
                let freq = 2. * tf / (tf + 0.8 + (length / 400.).sqrt());
                let def = evidence(flags >> 30);
                let path = evidence((flags >> 28) & 3);
                let score = &mut scores[p.file as usize];
                score.lexical += weight * idf * (freq + def + path);
                let anchor = weight * idf * (freq.min(1.) + 2. * def);
                if anchor > score.anchor {
                    score.anchor = anchor;
                    score.start = flags & LINE;
                }
            }
        }
        let vector = self.model.as_ref().and_then(|m| m.embed(query));
        let peak = scores.iter().map(|s| s.lexical).fold(1., f32::max);
        for (s, file) in scores.iter_mut().zip(&self.files) {
            let similarity = vector.as_ref().map_or(0., |v| embed::cosine(v, &file.vector)).max(0.);
            let mut score = s.lexical / peak + 0.6 * similarity.powi(2);
            score *= match file.role {
                Role::Core => 1.,
                Role::Test if tests => 1.,
                Role::Doc if docs => 1.,
                _ => 0.68,
            };
            if mentions.matches(&file.path) {
                score += 1.5;
            }
            s.total = score;
        }
        // Only propagate original scores; cycles and high fan-out must not
        // crowd direct matches out. Prefer dependencies over generic callers.
        for i in top(&scores, 8) {
            let neighbors = self.graph.neighbors(i as u32, &self.files[i].links);
            let weight = scores[i].total / (1. + neighbors.len() as f32).sqrt();
            for e in neighbors {
                let other = &mut scores[e.file as usize];
                other.support += weight * if e.incoming { 0.16 } else { 0.32 };
                if e.incoming && other.start == 0 {
                    other.start = e.line;
                }
            }
        }
        for s in &mut scores {
            s.total += s.support.min(0.35);
        }
        let hits = top(&scores, limit)
            .into_iter()
            .map(|i| {
                let doc = &self.files[i];
                let mut hit = LiveHit { file: doc.path.clone(), start: scores[i].start.max(1), impact: vec![], uses: vec![] };
                let mut neighbors = self.graph.neighbors(i as u32, &doc.links);
                neighbors.sort_by(|a, b| scores[b.file as usize].total.total_cmp(&scores[a.file as usize].total));
                for e in neighbors {
                    let rows = if e.incoming { &mut hit.impact } else { &mut hit.uses };
                    if rows.len() < 3 {
                        rows.push(Relation { file: self.files[e.file as usize].path.clone(), line: e.line, kind: e.kind });
                    }
                }
                hit
            })
            .collect();
        LiveResult { hits, semantic: vector.is_some() }
    }
}

#[test]
fn live_ranking_matches_component_oracle() {
    for (pair, expected) in [0., 0.8, 2., 2.].into_iter().enumerate() {
        assert_eq!(evidence(pair as u32), expected);
    }
    let mut tails: Vec<_> = (0..20).map(|i| format!("a{i}/b.rs")).collect();
    tails.extend(["λ/a", "a/b.rs", "b", "λ/a/b.rs"].map(String::from));
    for n in 0..=tails.len() {
        let matcher = PathTails::new(&tails[..n]);
        for prefix in ["", "λ/", "Aa", "dir.v1/"] {
            for tail in &tails {
                for ext in ["", ".rs", ".α", "x"] {
                    let file = format!("{prefix}{}{ext}", tail.to_ascii_uppercase());
                    let stem = file.rsplit_once('.').map_or(&file[..], |(s, _)| s);
                    let expected = [&file[..], stem].iter().any(|s| {
                        let parts: Vec<_> = s.split('/').collect();
                        (0..parts.len()).any(|i| tails[..n].contains(&parts[i..].join("/").to_ascii_lowercase()))
                    });
                    assert_eq!(matcher.matches(&file), expected, "{file} {n}");
                }
            }
        }
    }
}
