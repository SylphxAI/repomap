//! Reject filenames whose tokens cannot match any query term. The original
//! tokenizer still scores all potential matches, including prefix collisions.
use super::tokenize;

/// Share of query words found in a file's name or parent folder; a word and a
/// name part match when one starts with the other and the shorter has 3+
/// letters ("route" ~ "routing", "dependency" ~ "dependencies").
pub(super) fn path_match(path: &str, words: &[String]) -> f32 {
    let mut segs = path.rsplit('/');
    let name = segs.next().unwrap_or(path);
    let stem = name.split('.').next().unwrap_or(name);
    let mut parts = tokenize(stem);
    if let Some(dir) = segs.next() {
        parts.extend(tokenize(dir));
    }
    let hit = words
        .iter()
        .filter(|w| {
            parts.iter().any(|p| {
                let (short, long) = if w.len() <= p.len() { (w.as_str(), p.as_str()) } else { (p.as_str(), w.as_str()) };
                // Tokenizer output is ASCII, so trimming the last two letters
                // is a slice, not an allocation for every path-word pair.
                short.len() >= 3 && (long.starts_with(short) || short.len() > 5 && long.starts_with(&short[..short.len() - 2]))
            })
        })
        .count();
    let r = hit as f32 / words.len() as f32;
    if r >= 0.1 {
        r
    } else {
        0.0
    }
}

/// Tests, examples, docs, compatibility shims and re-export files rank lower.
pub(super) fn path_penalty(f: &crate::index::FileEntry) -> f32 {
    use crate::index::Role;
    let p = f.path.as_str();
    let name = p.rsplit('/').next().unwrap_or(p);
    let compat =
        p.split('/').any(|s| s.eq_ignore_ascii_case("compat") || s.eq_ignore_ascii_case("_compat") || s.eq_ignore_ascii_case("legacy"));
    let kind = if name.eq_ignore_ascii_case("__init__.py") || name.eq_ignore_ascii_case("package-info.java") {
        1
    } else if name.as_bytes().last_chunk::<5>().is_some_and(|ext| ext.eq_ignore_ascii_case(b".d.ts")) {
        2
    } else {
        0
    };
    f32::from_bits(crate::kernels::path_penalty((f.role == Role::Core) as u64, compat as u64, kind, f.lang.is_none() as u64) as u32)
}

pub(super) struct PathWords<'a> {
    words: &'a [String],
    prefixes: [u64; 64],
}

// Every matching subword is a contiguous ASCII substring with at least
// three matching bytes, even after the optional suffix trim.
fn bucket(bytes: &[u8]) -> (usize, u64) {
    let key = bytes[..3].iter().fold(0usize, |h, b| h * 37 + b.to_ascii_lowercase() as usize);
    ((key >> 6) & 63, 1 << (key & 63))
}

impl<'a> PathWords<'a> {
    pub(super) fn new(words: &'a [String]) -> Self {
        let mut prefixes = [0u64; 64];
        for w in words {
            let (i, bit) = bucket(w.as_bytes());
            prefixes[i] |= bit;
        }
        Self { words, prefixes }
    }

    pub(super) fn score(&self, path: &str) -> f32 {
        let mut segs = path.rsplit('/');
        let name = segs.next().unwrap_or(path);
        let stem = name.split('.').next().unwrap_or(name);
        let dir = segs.next().unwrap_or("");
        let candidate = |s: &str| {
            s.as_bytes().windows(3).any(|part| {
                let (i, bit) = bucket(part);
                self.prefixes[i] & bit != 0
            })
        };
        if candidate(stem) || candidate(dir) {
            path_match(path, self.words)
        } else {
            0.0
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_penalty_preserves_each_rounded_product() {
        for flags in 0..8 {
            let core = flags & 1;
            let compat = flags >> 1 & 1;
            let unknown = flags >> 2;
            for (kind, factor) in [1.0, 0.5, 0.7].into_iter().enumerate() {
                let mut expected = if core != 0 { 1.0_f32 } else { 0.3 };
                if compat != 0 {
                    expected *= 0.3;
                }
                expected *= factor;
                if unknown != 0 {
                    expected *= 0.85;
                }
                assert_eq!(crate::kernels::path_penalty(core, compat, kind as u64, unknown), u64::from(expected.to_bits()));
            }
        }
    }

    #[test]
    fn prefilter_keeps_case_splits_parent_names_and_trimmed_matches() {
        for query in ["server", "Router", "integration", "parse_url", "api", "dependency", "cache worker"] {
            let words = super::super::query_words(query);
            let matcher = PathWords::new(&words);
            for path in [
                "src/HTTPServer.go",
                "Router.rs",
                "src/integration-tests/case.ts",
                "λ/parse_URL.py",
                "Api/v2.go",
                "dependencies.rb",
                "foo.cache/Worker.js",
                "src/name.worker.rs",
                "README",
                "🟨.txt",
            ] {
                assert_eq!(matcher.score(path), path_match(path, &words), "{path} {query}");
            }
        }
    }
}
