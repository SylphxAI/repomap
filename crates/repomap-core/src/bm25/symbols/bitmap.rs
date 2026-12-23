//! Exact masks for frequent name tokens. Sparse hash buckets and names
//! containing whitespace are verified by the full matcher.
use super::*;

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub(super) struct Common(Vec<(String, Vec<u64>)>);

impl Common {
    pub fn from_index(index: &Index, ids: &[Vec<u32>]) -> Self {
        let n = index.symbols.len();
        if n < 65536 {
            return Self::default();
        }
        // Only dense buckets could possibly contain a frequent token.
        let minimum = n / 64;
        let mut counts: HashMap<String, usize> = HashMap::new();
        for (name, occurrences) in &index.by_name {
            let mut parts = tokenize(name);
            parts.sort_unstable();
            parts.dedup();
            for token in parts {
                if ids[bucket(&token)].len() >= minimum {
                    *counts.entry(token).or_default() += occurrences.len();
                }
            }
        }
        let mut selected: Vec<_> = counts.into_iter().filter(|(_, count)| *count >= minimum).collect();
        selected.sort_unstable_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        selected.truncate(64);
        if selected.is_empty() {
            return Self::default();
        }
        let mut masks: Vec<_> = selected.into_iter().map(|(s, _)| (s, vec![0; n.div_ceil(64)])).collect();
        masks.sort_unstable_by(|a, b| a.0.cmp(&b.0));
        for (name, occurrences) in &index.by_name {
            for token in tokenize(name) {
                if let Ok(slot) = masks.binary_search_by(|k| k.0.cmp(&token)) {
                    let bits = &mut masks[slot].1;
                    for &id in occurrences {
                        bits[id as usize / 64] |= 1 << (id % 64);
                    }
                }
            }
        }
        Self(masks)
    }
}

impl Postings {
    pub fn fast(&self, terms: &[String], mut visit: impl FnMut(usize, u32)) -> bool {
        if self.common.0.is_empty() || terms.len() > 16 || terms.len() < 2 {
            return false;
        }
        let mut dense = Vec::new();
        let mut slow = vec![self.spaced.as_slice()];
        for term in terms {
            match self.common.0.binary_search_by(|k| k.0.cmp(term)) {
                Ok(slot) => dense.push(&self.common.0[slot].1),
                Err(_) => slow.push(&self.ids[bucket(term)]),
            }
        }
        if dense.len() < 2 {
            return false;
        }
        let words = dense[0].len();
        if slow.iter().map(|s| s.len()).sum::<usize>() > words * 2 {
            return false;
        }
        let mut sparse = vec![0u64; words];
        for row in slow {
            for &id in row {
                sparse[id as usize / 64] |= 1 << (id % 64);
            }
        }
        for (word, pending) in sparse.into_iter().enumerate() {
            let mut one = 0;
            let mut candidates = pending;
            for &mask in &dense {
                candidates |= one & mask[word];
                one |= mask[word];
            }
            while candidates != 0 {
                let bit = candidates.trailing_zeros();
                let flag = 1u64 << bit;
                let hits = if flag & pending != 0 { 0 } else { dense.iter().filter(|mask| mask[word] & flag != 0).count() as u32 };
                visit(word * 64 + bit as usize, hits);
                candidates &= candidates - 1;
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_and_uncertain_candidates_are_disjoint() {
        let mut p = Postings::new();
        p.common.0 = vec![("blue".into(), vec![7, 5]), ("red".into(), vec![6, 1])];
        p.ids[bucket("extra")] = vec![0, 1];
        p.spaced = vec![2];
        for (q, expected) in [
            ("red blue", vec![(1, 2), (2, 0), (64, 2)]),
            ("red blue extra", vec![(0, 0), (1, 0), (2, 0), (64, 2)]),
            ("blue blue red", vec![(0, 2), (1, 3), (2, 0), (64, 3), (66, 2)]),
        ] {
            let mut got = Vec::new();
            assert!(p.fast(&tokenize(q), |i, h| got.push((i, h))));
            assert_eq!(got, expected);
        }
    }
}
