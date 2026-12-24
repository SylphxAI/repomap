//! Keep the same query vocabulary across files and sites. IDF for selection
//! comes from the core. For weighting we use *local* document frequency: a
//! term recurring in every contender is weak evidence for choosing among them.
use super::{ratio, File, Index};
use repomap_core::tokenize::tokenize;
use std::collections::{BTreeMap, HashMap};

#[derive(Default)]
pub(super) struct Terms {
    query: String,
    masks: HashMap<String, u64>,
    weights: [f64; 32],
    total: f64,
    pub title: u64,
    pub identifiers: u64,
}

impl Terms {
    pub fn new(index: &Index, query: &str, files: &[File]) -> Self {
        let mut terms = Self { query: query.to_ascii_lowercase(), ..Default::default() };
        let head = query.trim().lines().next().unwrap_or("");
        let head = &head[..head.floor_char_boundary(head.len().min(240))];
        let mut tf = BTreeMap::new();
        for t in tokenize(query).into_iter().take(1024) {
            *tf.entry(t).or_insert(0_f32) += 1.;
        }
        let mut ids = Vec::new();
        for word in query.split(|c: char| !c.is_ascii_alphanumeric() && c != '_').take(1024) {
            if word.contains('_') || word.as_bytes().windows(2).any(|p| p[0].is_ascii_lowercase() && p[1].is_ascii_uppercase()) {
                ids.push(word.to_ascii_lowercase());
            }
        }
        let mut boost = tf.into_iter().map(|(t, f)| (t, 1. + f.ln().min(2.) * 0.5)).collect::<BTreeMap<_, _>>();
        for word in tokenize(head).iter().chain(&ids) {
            if let Some(w) = boost.get_mut(word) {
                *w = (*w + 0.75).min(4.);
            }
        }
        let selected = index.bm25.cap_terms(boost.into_iter().collect(), terms.weights.len());
        for (i, (word, w)) in selected.into_iter().enumerate() {
            terms.masks.insert(word, 1 << i);
            terms.weights[i] = w as f64;
        }
        terms.title = terms.scan(head);
        for id in ids {
            terms.identifiers |= terms.term(&id);
        }
        let mut df = [0; 32];
        for f in files {
            let mut found = terms.scan(&f.hits[0].1.file);
            for (_, h) in &f.hits {
                for t in &h.matched {
                    found |= terms.term(t);
                }
                for (_, line) in &h.snippet {
                    found |= terms.scan(line);
                }
            }
            while found != 0 {
                df[found.trailing_zeros() as usize] += 1;
                found &= found - 1;
            }
        }
        for (w, n) in terms.weights.iter_mut().zip(df) {
            *w *= 1. + ((files.len() + 1) as f64 / (n + 1) as f64).ln();
            terms.total += *w;
        }
        terms
    }
    pub fn count(&self) -> usize {
        self.masks.len()
    }
    pub fn literal(&self, name: &str) -> bool {
        name.len() >= 3 && self.query.contains(&name.to_ascii_lowercase())
    }
    pub fn term(&self, word: &str) -> u64 {
        self.masks.get(word).copied().unwrap_or_default()
    }
    pub fn scan(&self, text: &str) -> u64 {
        tokenize(text).iter().fold(0, |bits, t| bits | self.term(t))
    }
    pub fn weight(&self, mut bits: u64) -> f64 {
        let mut sum = 0.;
        while bits != 0 {
            sum += self.weights[bits.trailing_zeros() as usize];
            bits &= bits - 1;
        }
        ratio(sum, self.total)
    }
}
