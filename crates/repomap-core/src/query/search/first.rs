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
        let core = role == Role::Core;
        let prose = file
            .rsplit_once('.')
            .is_some_and(|(_, ext)| ["md", "mdx", "rst", "adoc", "txt"].iter().any(|suffix| ext.eq_ignore_ascii_case(suffix)));
        // Avoid tokenizing files that cannot receive a stem bonus.
        let score = |exact: bool, phrase: bool| {
            f32::from_bits(
                crate::kernels::description_path(core as u64, prose as u64, self.prose as u64, exact as u64, phrase as u64) as u32
            )
        };
        if !core || prose {
            return score(false, false);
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
        score(exact, phrase)
    }

    fn symbol(&self, name: &str, owner: Option<&str>) -> f32 {
        let named = self.names.contains(&name);
        let owner = owner.is_some_and(|s| self.names.contains(&s));
        f32::from_bits(crate::kernels::description_symbol(named as u64, owner as u64) as u32)
    }
}

pub(super) fn rerank<C>(index: &Index, query: &str, words: &[String], rows: &mut [(u32, C, f32)], symbol: impl Fn(&C) -> Option<u32>) {
    if rows.len() < 2 || query.len() > 128 || query.contains(['\n', '\r']) || crate::tune::manual_search() {
        return;
    }
    let profile = match std::env::var("REPOMAP_FIRST").as_deref() {
        Ok("1") => 1,
        Ok("2") => 2,
        Ok("3") => 3,
        Ok("0" | "off" | "false") => return,
        _ => 0,
    };
    let weight = f32::from_bits(crate::kernels::description_weight(profile, index.bm25.chunks.len() as u64) as u32);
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
    fn seeded_short_descriptions_preserve_score_bits() {
        let mut seed = 0xd89e_eaf5_u32;
        for _ in 0..4096 {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let flag = |mask: u32| seed & mask != 0;
            let suffix = if flag(1) { " documentation" } else { "" };
            let q = format!("request options Worker queues new_job{suffix}");
            let words = query_words(&q);
            let intent = Intent::new(&q, &words).unwrap();
            let role = if flag(2) { Role::Core } else { Role::Test };
            let (stem, boost) = [("RequestOptions", 0.13_f32), ("OptionsForRequest", 0.0), ("_options", 0.16), ("optionally", 0.0)]
                [(seed >> 2 & 3) as usize];
            let ext = if flag(16) { "MD" } else { "py" };
            let actual = intent.path(&format!("src/{stem}.{ext}"), role);
            let expected = if role != Role::Core {
                0.0
            } else if ext == "py" {
                boost
            } else if suffix.is_empty() {
                -0.45
            } else {
                0.0
            };
            assert_eq!(actual.to_bits(), expected.to_bits());
            let name = if flag(32) { "new_job" } else { "queues" };
            let owner = if flag(64) { "Worker" } else { "worker" };
            let expected = if flag(32) {
                0.25_f32
            } else if flag(64) {
                0.12
            } else {
                0.0
            };
            assert_eq!(intent.symbol(name, Some(owner)).to_bits(), expected.to_bits());
            let profile = u64::from(seed >> 7 & 3);
            let chunks = 19_999 + u64::from(seed >> 9 & 3);
            let weight = match profile {
                2 => 1.5_f32,
                3 => 0.7,
                0 if chunks > 20_000 => 0.7,
                _ => 1.0,
            };
            assert_eq!(crate::kernels::description_weight(profile, chunks), u64::from(weight.to_bits()));
        }
    }

    #[test]
    fn reject_multiline_or_overlong_descriptions() {
        let words = query_words("worker queues");
        assert!(Intent::new("one\ntwo", &words).is_none());
        assert!(Intent::new(&"x".repeat(129), &words).is_none());
    }
}
