//! Lazy posting lists for the symbol component of multi-word search.
//! Hash collisions can cause extra work only. Every selected name goes
//! through the original scoring function, including the exact token checks.

use super::{tokenize, Bm25};
use crate::index::Index;

const BUCKETS: usize = 4096;
fn bucket(term: &str) -> usize {
    term.bytes().fold(0usize, |h, b| h.wrapping_mul(131).wrapping_add(b as usize)) % BUCKETS
}

pub(super) struct Postings {
    ids: Vec<Vec<u32>>,
    // For a query containing whitespace, exact and qualified equality
    // require whitespace in the name or the owner. Always verify these.
    spaced: Vec<u32>,
}

impl Postings {
    fn new() -> Self {
        Self { ids: vec![Vec::new(); BUCKETS], spaced: Vec::new() }
    }

    fn add(&mut self, name: &str, ids: &[u32], owner_has_space: impl Fn(u32) -> bool) {
        if name.contains(char::is_whitespace) {
            self.spaced.extend_from_slice(ids);
        } else {
            self.spaced.extend(ids.iter().copied().filter(|&id| owner_has_space(id)));
        }
        let mut keys: Vec<_> = tokenize(name).iter().map(|s| bucket(s)).collect();
        keys.sort_unstable();
        keys.dedup();
        for key in keys {
            self.ids[key].extend_from_slice(ids);
        }
    }

    fn candidates(&self, n: usize, terms: &[String]) -> Vec<usize> {
        let mut out = Vec::new();
        let mut hits = vec![0u8; n];
        for &id in &self.spaced {
            hits[id as usize] = 2;
            out.push(id as usize);
        }
        // Repeated query terms count repeatedly in the original scorer.
        // After two visits to a bucket, every member is already selected.
        let mut visits = [0u8; BUCKETS];
        for term in terms {
            let key = bucket(term);
            if visits[key] == 2 {
                continue;
            }
            visits[key] += 1;
            for &id in &self.ids[key] {
                let i = id as usize;
                match hits[i] {
                    0 => hits[i] = 1,
                    1 => {
                        hits[i] = 2;
                        out.push(i);
                    }
                    _ => {}
                }
            }
        }
        out
    }
}

impl Bm25 {
    pub(crate) fn prose_symbols(&self, index: &Index, terms: &[String]) -> Vec<usize> {
        let lists = self.symbol_postings.get_or_init(|| {
            let mut lists = Postings::new();
            for (name, ids) in &index.by_name {
                lists.add(name, ids, |id| index.symbols[id as usize].owner.as_ref().is_some_and(|o| o.contains(char::is_whitespace)));
            }
            lists
        });
        lists.candidates(index.symbols.len(), terms)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_potential_match_is_returned_once() {
        let names = ["readFile", "read", "File", "readFile", "read read", "山", "a", "run", "read_file", "a-b"];
        let mut p = Postings::new();
        p.add(names[0], &[0, 3], |_| false);
        for (i, name) in names.iter().enumerate().skip(1) {
            if i != 3 {
                p.add(name, &[i as u32], |id| id == 7);
            }
        }
        let long = "read ".repeat(300);
        for q in ["read file", "read read", "readFile example", "read me.run", "a b", "山 a", "file file", "read_file test", &long] {
            let terms = tokenize(q);
            let mut ids = p.candidates(names.len(), &terms);
            ids.sort_unstable();
            assert!(ids.windows(2).all(|pair| pair[0] != pair[1]));
            for (i, name) in names.iter().enumerate() {
                let tokens = tokenize(name);
                if terms.iter().filter(|t| tokens.contains(*t)).count() >= 2 || *name == q || (i == 7 && q == "read me.run") {
                    assert!(ids.contains(&i), "missing {name} for {q}");
                }
            }
        }
    }
}
