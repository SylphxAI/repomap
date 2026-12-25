//! Lazy posting lists and trigram masks for symbol search.
//! Hash collisions can cause extra work only. Every selected name goes
//! through the original scoring function, including the exact token checks.

use super::{tokenize, Bm25};
use crate::index::Index;
use std::collections::HashMap;

mod bitmap;
const BUCKETS: usize = 4096;
fn bucket(term: &str) -> usize {
    term.bytes().fold(0usize, |h, b| h.wrapping_mul(131).wrapping_add(b as usize)) % BUCKETS
}

#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct Postings {
    common: bitmap::Common,
    ids: Vec<Vec<u32>>,
    // For a query containing whitespace, exact and qualified equality
    // require whitespace in the name or the owner. Always verify these.
    spaced: Vec<u32>,
}

impl Postings {
    fn new() -> Self {
        Self { common: Default::default(), ids: vec![Vec::new(); BUCKETS], spaced: Vec::new() }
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

    // Buckets include subwords. An exact name must have the same entire
    // ASCII-folded mask, so skip unrelated rows before decoding mounted
    // symbols. The caller still checks the name for mask collisions and case.
    fn exact_candidates<'a>(&'a self, lower: &str, masks: Option<&'a [u64]>) -> impl Iterator<Item = u32> + 'a {
        let required = trigrams(lower);
        self.ids[bucket(lower)].iter().copied().filter(move |&id| masks.is_none_or(|m| m[id as usize] == required))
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
        // Avoid zeroing the 4 KiB visit table on typical short queries.
        let mut mark = |key: usize| {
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
        };
        if terms.len() <= 32 {
            let mut seen = [(0u16, 0u8); 32];
            let mut seen_len = 0usize;
            for term in terms {
                let key = bucket(term);
                let count = match seen[..seen_len].iter_mut().find(|(k, _)| *k == key as u16) {
                    Some((_, c)) => c,
                    None => {
                        seen[seen_len] = (key as u16, 0);
                        seen_len += 1;
                        &mut seen[seen_len - 1].1
                    }
                };
                if *count < 2 {
                    *count += 1;
                    mark(key);
                }
            }
            return out;
        }
        let mut visits = [0u8; BUCKETS];
        for term in terms {
            let key = bucket(term);
            if visits[key] < 2 {
                visits[key] += 1;
                mark(key);
            }
        }
        out
    }
}

// Use the same ASCII-folded UTF-8 bytes as starts_with and contains. Any
// matching substring contributes every query bit, even across non-ASCII
// code points. Hash collisions only admit more candidates for exact checks.
fn trigrams(lower: &str) -> u64 {
    lower.as_bytes().windows(3).fold(0, |bits, w| {
        let key = u32::from_le_bytes([w[0], w[1], w[2], 0]);
        bits | (1u64 << (key.wrapping_mul(0x9e37_79b1) >> 26))
    })
}

fn visit_word(masks: &[u64], query: &str, overlap: Vec<usize>, mut visit: impl FnMut(usize)) {
    let required = trigrams(query);
    // Token overlap (e.g. parse_config -> parseConfig) can match without
    // any substring. Visit only the difference, so no id scores twice.
    for i in overlap {
        if masks[i] & required != required {
            visit(i);
        }
    }
    for (i, &mask) in masks.iter().enumerate() {
        if mask & required == required {
            visit(i);
        }
    }
}

// The tokenizer always emits an ASCII identifier of 2..=64 bytes as a
// whole token, in addition to any subwords. A matching name must therefore
// have an entry in that bucket. Verify equality to exclude collisions.
fn identifiers(lists: Option<&Postings>, names: &[String], wanted: &mut HashMap<String, Vec<u32>>, cap: usize) {
    let indexed = |s: &String| (2..=64).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
    if let Some(lists) = lists.filter(|_| wanted.keys().all(indexed)) {
        for (key, ids) in wanted {
            for &id in &lists.ids[bucket(key)] {
                if names[id as usize] == *key {
                    ids.push(id);
                    if ids.len() > cap {
                        break;
                    }
                }
            }
            // Over-cap names are discarded. Retain declaration order for
            // the rest even though buckets are built in hash map order.
            if ids.len() <= cap {
                ids.sort_unstable();
            }
        }
    } else {
        for (i, nl) in names.iter().enumerate() {
            if let Some(ids) = wanted.get_mut(nl.as_str()) {
                if ids.len() <= cap {
                    ids.push(i as u32);
                }
            }
        }
    }
}

impl Bm25 {
    pub(crate) fn collect_identifiers(&self, index: &Index, wanted: &mut HashMap<String, Vec<u32>>, cap: usize) {
        // Reuse an existing prose index. A first short query need not build one.
        if index.symbols.mapped()
            && wanted.keys().all(|k| (2..=64).contains(&k.len()) && k.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'))
        {
            if let Some(lists) = self.symbol_postings.get() {
                let masks = self.name_trigrams.get().map(Box::as_ref);
                for (name, ids) in wanted {
                    ids.extend(
                        lists
                            .exact_candidates(name, masks)
                            .filter(|&id| index.symbols[id as usize].name.eq_ignore_ascii_case(name))
                            .take(cap.saturating_add(1)),
                    );
                }
                return;
            }
        }
        identifiers(self.symbol_postings.get(), &index.names_lower, wanted, cap);
    }

    pub(crate) fn word_symbols(&self, index: &Index, lower: &str, terms: &[String], mut visit: impl FnMut(usize, u32)) {
        let masks = self.name_trigrams.get_or_init(|| index.names_lower.iter().map(|n| trigrams(n)).collect());
        let required = trigrams(lower);
        if terms.len() > 1 {
            self.visit_prose(index, terms, |i, hits| {
                if masks[i] & required != required {
                    visit(i, hits)
                }
            });
        }
        visit_word(masks, lower, vec![], |i| visit(i, 0));
    }

    pub(crate) fn visit_prose(&self, index: &Index, terms: &[String], mut visit: impl FnMut(usize, u32)) {
        self.prepare_names(index);
        let p = self.symbol_postings.get().unwrap();
        if !p.fast(terms, &mut visit) {
            for i in p.candidates(index.symbols.len(), terms) {
                visit(i, 0);
            }
        }
    }
    pub(crate) fn prepare_names(&self, index: &Index) {
        if self.symbol_postings.get().is_some() {
            return;
        }
        self.symbol_postings.get_or_init(|| {
            let mut lists = Postings::new();
            for (name, ids) in &index.by_name {
                lists.add(name, ids, |id| index.symbols[id as usize].owner.as_ref().is_some_and(|o| o.contains(char::is_whitespace)));
            }
            // The serialized snapshot must not depend on HashMap iteration.
            for rows in &mut lists.ids {
                rows.sort_unstable();
            }
            lists.spaced.sort_unstable();
            lists.common = bitmap::Common::from_index(index, &lists.ids);
            lists
        });
        self.name_trigrams.get_or_init(|| index.names_lower.iter().map(|n| trigrams(n)).collect());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_masks_skip_subwords_before_symbol_access() {
        let names = ["readFile", "read", "read_file", "READ", "file_read", "read"];
        let mut p = Postings::new();
        for (i, name) in names.iter().enumerate() {
            p.add(name, &[i as u32], |_| false);
        }
        let masks = names.map(|n| trigrams(&n.to_ascii_lowercase()));
        assert_eq!(p.exact_candidates("read", None).count(), names.len());
        let candidates = || p.exact_candidates("read", Some(&masks));
        assert_eq!(candidates().collect::<Vec<_>>(), [1, 3, 5]);
        assert_eq!(candidates().filter(|&i| names[i as usize] == "read").collect::<Vec<_>>(), [1, 5]);
        assert_eq!(candidates().filter(|&i| names[i as usize].eq_ignore_ascii_case("read")).take(2).collect::<Vec<_>>(), [1, 3]);
    }

    #[test]
    fn exact_masks_leave_collisions_for_verification() {
        // Both two-byte names hash to the same bucket and have no trigrams.
        let mut p = Postings::new();
        p.add("o1", &[0], |_| false);
        p.add("0n", &[1], |_| false);
        let masks = [trigrams("o1"), trigrams("0n")];
        assert_eq!(p.exact_candidates("o1", Some(&masks)).collect::<Vec<_>>(), [0, 1]);
    }

    #[test]
    fn exact_identifiers_match_full_scan_across_collisions_and_caps() {
        let long = "x".repeat(65);
        let names = ["read", "readFile", "READ", "read_file", "read", "File", "file", "a.$", "a", &long];
        let mut postings = Postings::new();
        for (i, name) in names.iter().enumerate().rev() {
            postings.add(name, &[i as u32], |_| false);
        }
        let lower: Vec<_> = names.iter().map(|n| n.to_ascii_lowercase()).collect();
        for keys in [vec!["read", "file", "read_file", "readfile", "missing"], vec!["a", "a.$", &long]] {
            for cap in [0, 1, 2, 5] {
                let run = |lists| {
                    let mut wanted: HashMap<_, _> = keys.iter().map(|k| (k.to_string(), Vec::new())).collect();
                    identifiers(lists, &lower, &mut wanted, cap);
                    wanted.retain(|_, ids| ids.len() <= cap);
                    wanted
                };
                assert_eq!(run(Some(&postings)), run(None));
            }
        }
    }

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

    #[test]
    fn every_utf8_substring_is_a_mask_subset() {
        for name in ["parse_config", "àÁ_Ω/UTF8", "用戶.資料", "é🦀!Byte#42", "aaaaaaaa", "X"] {
            let name = name.to_ascii_lowercase();
            let mask = trigrams(&name);
            for (i, _) in name.char_indices() {
                for (j, ch) in name.char_indices().filter(|&(j, _)| j >= i) {
                    let sub = trigrams(&name[i..j + ch.len_utf8()]);
                    assert_eq!(mask & sub, sub);
                }
            }
        }
    }

    #[test]
    fn word_filter_agrees_with_full_scan_scores() {
        // Independent full scan: the original exact, prefix, substring, and
        // repeated query term scores before any candidate pruning.
        let names = [
            "read",
            "readread",
            "READ",
            "readFile",
            "ReadFileBytes",
            "read_file",
            "fast_read_file",
            "read.read",
            "file_read",
            "ReadFile",
            "read-read",
            "read read",
            "HTTPServer2",
            "decodeHTTPHeader",
            "value+test",
            "testValue",
            "über_name",
            "ü",
            "À",
            "資料_2",
            "山",
            "x🦀!y",
            "🦀!",
            "readFile9",
        ];
        let mut p = Postings::new();
        for (i, name) in names.iter().enumerate() {
            p.add(name, &[i as u32], |_| false);
        }
        let lower: Vec<_> = names.iter().map(|n| n.to_ascii_lowercase()).collect();
        let masks: Vec<_> = lower.iter().map(|n| trigrams(n)).collect();
        for query in [
            "rea",
            "READ",
            "read_file",
            "file_read",
            "read_read",
            "file_file",
            "READ-FILE",
            "readFile",
            "value+test",
            "read::file",
            "HTTP_Server2",
            "http_header",
            "über",
            "資料",
            "山",
            "🦀!",
            "READ/READ",
            "no_match",
            "readFile9",
        ] {
            let q = query.to_ascii_lowercase();
            let terms = tokenize(query);
            let score = |i: usize| -> f32 {
                let n = &lower[i];
                if n.as_str() == q {
                    3.0
                } else if n.starts_with(&q) {
                    2.0
                } else if q.len() >= 4 && n.contains(&q) {
                    1.5
                } else {
                    let tokens = tokenize(names[i]);
                    let hits = terms.iter().filter(|t| tokens.contains(*t)).count();
                    if hits >= 2 {
                        hits as f32 / terms.len() as f32
                    } else {
                        0.0
                    }
                }
            };
            let expected: Vec<_> = (0..names.len()).map(score).collect();
            let mut actual = vec![0.0; names.len()];
            let mut seen = vec![false; names.len()];
            let overlap = if terms.len() > 1 { p.candidates(names.len(), &terms) } else { Vec::new() };
            visit_word(&masks, &q, overlap, |i| {
                assert!(!std::mem::replace(&mut seen[i], true), "duplicate {i} for {q}");
                actual[i] = score(i);
            });
            assert_eq!(actual, expected, "{query}");
        }
    }
}

pub(super) mod cache {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};
    use std::sync::OnceLock;
    pub fn serialize<T: Serialize, S: Serializer>(field: &OnceLock<T>, s: S) -> Result<S::Ok, S::Error> {
        field.get().serialize(s)
    }
    pub fn deserialize<'de, T: Deserialize<'de>, D: Deserializer<'de>>(d: D) -> Result<OnceLock<T>, D::Error> {
        Ok(Option::<T>::deserialize(d)?.map(OnceLock::from).unwrap_or_default())
    }
}

impl Index {
    // A mounted search can resolve exact identifiers without deserializing
    // the call graph. Unindexed spellings use the complete name dictionary.
    pub(crate) fn named(&self, name: &str) -> Option<std::borrow::Cow<'_, [u32]>> {
        use std::borrow::Cow;
        if self.symbols.mapped() && (2..=64).contains(&name.len()) && name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_') {
            if let Some(p) = self.bm25.symbol_postings.get() {
                let masks = self.bm25.name_trigrams.get().map(Box::as_ref);
                let ids: Vec<_> =
                    p.exact_candidates(&name.to_ascii_lowercase(), masks).filter(|&i| self.symbols[i as usize].name == name).collect();
                return (!ids.is_empty()).then_some(Cow::Owned(ids));
            }
        }
        self.by_name.get(name).map(|v| Cow::Borrowed(v.as_slice()))
    }
}
