//! Reject filenames whose tokens cannot match any query term. The original
//! tokenizer still scores all potential matches, including prefix collisions.
use super::path_match;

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
