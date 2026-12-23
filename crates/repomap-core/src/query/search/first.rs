//! Break close hybrid matches using exact names from a short description.
//! The existing fuzzy path score can give the same credit to a component
//! and one of its users (`queue.rs` and `queue_metrics.rs`, for example).
use super::{tokenize, Index};
use crate::index::Role;

struct Intent<'a> {
    words: &'a [String],
    names: Vec<&'a str>,
    prose: bool,
}

impl<'a> Intent<'a> {
    fn new(query: &'a str, words: &'a [String]) -> Option<Self> {
        if words.is_empty() || query.len() > 128 || query.contains(['\n', '\r']) {
            return None;
        }
        // Require a spelling that looks like code before treating a word
        // as a case-sensitive symbol name. Ordinary verbs like "run" occur
        // as method names on unrelated classes throughout a project.
        let names = query
            .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
            .filter(|s| s.len() >= 3 && (s.trim_matches('_').contains('_') || s.bytes().any(|b| b.is_ascii_uppercase())))
            .collect();
        let prose = words.iter().any(|w| {
            matches!(
                w.as_str(),
                "doc"
                    | "docs"
                    | "documentation"
                    | "readme"
                    | "guide"
                    | "guides"
                    | "example"
                    | "examples"
                    | "changelog"
                    | "tutorial"
                    | "usage"
                    | "markdown"
                    | "mdx"
                    | "adoc"
                    | "rst"
                    | "txt"
            )
        }) || query
            .split_whitespace()
            .any(|w| w.trim_matches('`').rsplit_once('.').is_some_and(|(_, ext)| ext.eq_ignore_ascii_case("md")));
        Some(Self { words, names, prose })
    }

    fn path(&self, path: &str, role: Role) -> f32 {
        let file = path.rsplit('/').next().unwrap_or(path);
        // Root-level README files have no docs directory to set their
        // role. They often describe every feature without defining one.
        if role != Role::Core {
            return 0.0;
        }
        if file
            .rsplit_once('.')
            .is_some_and(|(_, ext)| ["md", "mdx", "rst", "adoc", "txt"].iter().any(|suffix| ext.eq_ignore_ascii_case(suffix)))
        {
            return if self.prose { 0.0 } else { -0.45 };
        }
        let stem = file.split('.').next().unwrap_or(file);
        let exact = self.words.iter().any(|word| stem.trim_matches('_').eq_ignore_ascii_case(word));
        // Prefer adjacent token matches in the order the user typed, e.g.
        // "request options" in RequestOptions over UnrelatedRequest.
        let phrase = if self.words.len() > 1 {
            let parts = tokenize(stem);
            self.words.windows(2).any(|pair| parts.windows(2).any(|p| pair == p))
        } else {
            false
        };
        (if exact { 0.16 } else { 0.0 }) + if phrase { 0.13 } else { 0.0 }
    }

    fn symbol(&self, name: &str, owner: Option<&str>) -> f32 {
        if self.names.contains(&name) {
            0.25
        } else if owner.is_some_and(|s| self.names.contains(&s)) {
            0.12
        } else {
            0.0
        }
    }
}

pub(super) fn rerank<C>(index: &Index, query: &str, words: &[String], rows: &mut [(u32, C, f32)], symbol: impl Fn(&C) -> Option<u32>) {
    if rows.len() < 2 || query.len() > 128 || query.contains(['\n', '\r']) || std::env::var_os("REPOMAP_TUNE").is_some() {
        return;
    }
    let weight = match std::env::var("REPOMAP_FIRST").as_deref() {
        Ok("1") => 1.0,
        Ok("2") => 1.5,
        Ok("3") => 0.7,
        Ok("0" | "off" | "false") => return,
        // The same cutoff distinguishes the two reciprocal-rank profiles.
        // More candidates make coincidental filename matches more likely.
        _ if index.bm25.chunks.len() > 20_000 => 0.7,
        _ => 1.0,
    };
    let Some(intent) = Intent::new(query, words) else { return };
    let best = rows.iter().map(|r| r.2).fold(0.0, f32::max);
    // Limit work to competitive hits. No source reads or full-index scan.
    // A file's chunks are grouped before sorting. Reuse its evidence.
    let mut last = None;
    let mut path = 0.0;
    for (file, chunk, score) in rows {
        // Apply any demotion to all of that file's subsequent chunks.
        // Otherwise a weaker paragraph in the same document can jump
        // ahead of the stronger paragraph that received the penalty.
        if *score < best * 0.5 && last != Some(*file) {
            continue;
        }
        let info = &index.files[*file as usize];
        if last != Some(*file) {
            last = Some(*file);
            path = intent.path(&info.path, info.role);
        }
        let declaration = if info.role == Role::Core && !intent.names.is_empty() {
            symbol(chunk).map_or(0.0, |id| {
                let s = &index.symbols[id as usize];
                intent.symbol(&s.name, s.owner.as_deref())
            })
        } else {
            0.0
        };
        *score *= 1.0 + weight * (path + declaration);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::query::search::query_words;

    #[test]
    fn exact_file_or_adjacent_pair_beats_partial_overlap() {
        let q = "how are request options applied";
        let words = query_words(q);
        let intent = Intent::new(q, &words).unwrap();
        assert!(intent.path("api/RequestOptions.java", Role::Core) > intent.path("api/OptionsForRequest.java", Role::Core));
        assert!(intent.path("src/_options.py", Role::Core) > intent.path("src/optionally.py", Role::Core));
        assert_eq!(intent.path("test/RequestOptions.java", Role::Test), 0.);
    }

    #[test]
    fn names_preserve_case_and_prose_requires_context() {
        let q = "how Worker queues a new_job";
        let words = query_words(q);
        let intent = Intent::new(q, &words).unwrap();
        assert!(intent.symbol("new_job", None) > intent.symbol("start", Some("Worker")));
        assert!(intent.symbol("start", Some("Worker")) > intent.symbol("start", Some("worker")));
        assert_eq!(intent.symbol("queues", None), 0.0);
        assert!(intent.path("README.md", Role::Core) < 0.0);
        assert_eq!(intent.path("docs/intro.md", Role::Doc), 0.0);
        assert!(Intent::new("one\ntwo", &words).is_none());
        assert!(Intent::new(&"x".repeat(129), &words).is_none());
        let q = "documentation for Worker queues";
        let words = query_words(q);
        assert_eq!(Intent::new(q, &words).unwrap().path("readme.MD", Role::Core), 0.0);
    }
}
