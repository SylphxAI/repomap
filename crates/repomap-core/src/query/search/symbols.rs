//! A query-local prefilter for symbol token overlap.
use super::{tokenize, HashMap};

pub(super) struct Overlap<'a> {
    prefixes: [u8; 4096],
    terms: &'a [String],
    counts: Option<HashMap<&'a str, usize>>,
}

// Collisions only increase the upper bound. No per-symbol index is needed.
fn bucket(bytes: &[u8]) -> usize {
    (bytes[0] as usize * 79 + bytes[1] as usize) & 4095
}

impl<'a> Overlap<'a> {
    pub(super) fn new(terms: &'a [String]) -> Self {
        let mut prefixes = [0u8; 4096];
        for term in terms {
            // The tokenizer emits whole identifiers and their contiguous
            // subwords, all ASCII-lowercased and at least two bytes long.
            let slot = &mut prefixes[bucket(term.as_bytes())];
            *slot = slot.saturating_add(1);
        }
        // A report can have thousands of tokens. Count those once rather
        // than checking the entire report for each candidate symbol.
        let counts = (terms.len() > 16).then(|| {
            let mut freq = HashMap::new();
            for term in terms {
                *freq.entry(term.as_str()).or_default() += 1;
            }
            freq
        });
        Self { prefixes, terms, counts }
    }

    // For lowercase words and numeric suffixes the tokenizer emits slices
    // of the original name. Count matching query positions in a bit mask.
    // Other boundaries (e.g. camel case) stay on the general tokenizer.
    fn borrowed_hits(&self, name: &str) -> Option<u32> {
        if !(2..=64).contains(&name.len()) || self.terms.len() > 16 {
            return None;
        }
        let mut parts = 0;
        let mut hits = 0u16;
        for part in name.split('_').filter(|p| !p.is_empty()) {
            parts += 1;
            if part.as_bytes()[0].is_ascii_digit() {
                if !part.bytes().all(|b| b.is_ascii_digit()) {
                    return None;
                }
            } else {
                if !part.bytes().all(|b| b.is_ascii_lowercase()) {
                    return None;
                }
                if part.len() >= 2 {
                    for (i, word) in self.terms.iter().enumerate() {
                        if word == part {
                            hits |= 1 << i;
                        }
                    }
                }
            }
        }
        if parts < 2 {
            hits = 0;
        }
        for (i, word) in self.terms.iter().enumerate() {
            if word == name {
                hits |= 1 << i;
            }
        }
        Some(hits.count_ones())
    }

    pub(super) fn score(&self, name: &str, lower: &str) -> f32 {
        // A positive score requires at least two query token hits. Their
        // first byte pairs must occur here, possibly at the same position
        // (e.g. "read read" or "readFile" and "read"). Count multiplicity.
        let mut possible = 0;
        for pair in lower.as_bytes().windows(2) {
            possible += self.prefixes[bucket(pair)] as usize;
            if possible >= 2 {
                break;
            }
        }
        if possible < 2 {
            return 0.0;
        }
        if self.counts.is_none() {
            if let Some(hits) = self.borrowed_hits(name) {
                return if hits >= 2 { hits as f32 / self.terms.len() as f32 } else { 0.0 };
            }
        }
        let mut tokens = tokenize(name);
        let hits = if let Some(counts) = &self.counts {
            tokens.sort_unstable();
            tokens.dedup();
            tokens.iter().filter_map(|t| counts.get(t.as_str())).sum()
        } else {
            self.terms.iter().filter(|t| tokens.contains(*t)).count()
        };
        if hits >= 2 {
            hits as f32 / self.terms.len() as f32
        } else {
            0.0
        }
    }
}

/// Match the exact owner.name spelling without constructing qualified names.
pub(super) fn qualified(owner: Option<&str>, lower: &str, query: &str) -> bool {
    let Some(owner) = owner else { return false };
    query.strip_suffix(lower).and_then(|p| p.strip_suffix('.')).is_some_and(|p| p.eq_ignore_ascii_case(owner))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_agreement_with_full_tokenization() {
        let long = "readFile file FileReader HTTP _value xx ".repeat(60);
        for query in [
            "readFile",
            "FILE file",
            "read read",
            "xx xx",
            "read file _read_ __ __",
            "123 123 45 45",
            "read45 file2026 xx",
            "file read file file read file file file file file file file file file file file",
            "45 45",
            "HTTP2Parser",
            "a_b c_d",
            "read Value",
            "ñ.read値File",
            "readFile \n\t file reader",
            &long,
        ] {
            let terms = tokenize(query);
            let scorer = Overlap::new(&terms);
            for name in [
                "readFile",
                "read",
                "ReRead",
                "read_file",
                "file_file_file",
                "FileReader",
                "read.readFile",
                "HTTP2Parser",
                "xx",
                "45",
                "read_45",
                "read_file_123",
                "_read_",
                "read45_file2026",
                "123",
                "123_45",
                "__",
                "read__file_123",
                "read___file__read",
                "file_read_file_file_12345678901234567890123456789012345678901234567890",
                "ñ.read値File",
                "_value",
                "",
                "a",
                "readFileReadFileReadFileReadFileReadFileReadFileReadFileReadFileReadFile",
            ] {
                let tokens = tokenize(name);
                let n = terms.iter().filter(|t| tokens.contains(*t)).count();
                let expected = if n >= 2 { n as f32 / terms.len() as f32 } else { 0.0 };
                assert_eq!(scorer.score(name, &name.to_ascii_lowercase()), expected, "{query:?} {name:?}");
            }
        }
    }

    #[test]
    fn exact_agreement_with_owner_formatting() {
        for owner in ["", "Reader", "A.B", "ñ.Value", "A"] {
            for name in ["", "read", "B.read", "ñ"] {
                let expected = format!("{owner}.{name}").to_ascii_lowercase();
                for q in ["a.b.read", "reader.read", "read", "read.", "ñ.value.ñ", &expected] {
                    assert_eq!(qualified(Some(owner), &name.to_ascii_lowercase(), q), q == expected);
                }
            }
        }
    }
}
