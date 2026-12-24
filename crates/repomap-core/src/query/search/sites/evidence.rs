//! A replacement's destination is not evidence that the old code lives there.
//! Keep the operands as written (including punctuation and short names).
use super::super::query_words;
use regex::Regex;
use std::sync::LazyLock;

fn old_side(title: &str) -> Option<&str> {
    static EDIT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)\b(?:replace|swap|rename|change|convert|migrate|switch|update|move|bump|upgrade|rewrite|turn|from)\s+(.+?)\s+(?:with|to|into|by|for)\s+\S").unwrap()
    });
    let source = if let Some(c) = EDIT.captures(title) {
        c.get(1)?.as_str()
    } else if let Some((_, old)) = title.split_once(" instead of ") {
        old
    } else {
        let (before, _) = title.split_once(" -> ").or_else(|| title.split_once(" → "))?;
        before.split_whitespace().next_back()?
    };
    let old = source.trim().trim_matches(['`', '\'', '"']);
    (!old.is_empty() && old.len() <= 160).then_some(old)
}

fn ident(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

// A match must end on both token boundaries. `bar` in `foobar` is not an
// occurrence, and quoting an expression must not require spaces around it.
fn contains(text: &str, needle: &str) -> bool {
    text.match_indices(needle).any(|(i, _)| {
        (!needle.starts_with(ident) || !text[..i].ends_with(ident))
            && (!needle.ends_with(ident) || !text[i + needle.len()..].starts_with(ident))
    })
}

pub(super) struct Evidence<'a> {
    words: Vec<String>,
    old: Option<&'a str>,
    quotes: Vec<&'a str>,
}

impl<'a> Evidence<'a> {
    pub(super) fn new(title: &'a str, query: &'a str) -> Self {
        static QUOTED: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r#"(?:`([^`\r\n]{2,160})`|"([^"\r\n]{2,160})"|'([^'\r\n]{2,160})')"#).unwrap());
        let quotes = QUOTED.captures_iter(query).take(16).filter_map(|c| c.iter().skip(1).flatten().next().map(|m| m.as_str())).collect();
        Self { words: query_words(title).into_iter().take(32).collect(), old: old_side(query.lines().next().unwrap_or(title)), quotes }
    }

    pub(super) fn useful(&self) -> bool {
        self.words.len() >= 2 || self.old.is_some() || !self.quotes.is_empty()
    }

    pub(super) fn score(&self, text: &str) -> (usize, bool) {
        let old = self.old.is_some_and(|s| contains(text, s));
        let quote = self.quotes.iter().filter(|s| contains(text, s)).map(|s| s.len()).max().unwrap_or(0);
        let low = text.to_ascii_lowercase();
        let mut count = 0;
        let mut weight = 0;
        let mut strong = false;
        for w in &self.words {
            if contains(&low, w) {
                count += 1;
                weight += w.len().min(16);
                strong |= w.contains('_') || w.len() >= 10;
            }
        }
        let explicit = old || quote >= 3;
        if count < 2 && !strong && !explicit {
            return (0, false);
        }
        (usize::from(old) * 1024 + quote * 4 + weight.min(128), explicit)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefer_existing_operand_over_destination_and_substrings() {
        let q = "Replace `get` with `getCachedValue` in load";
        let e = Evidence::new(q, q);
        assert!(e.score("obj.get(key)").0 > e.score("obj.getCachedValue(key)").0);
        assert_eq!(e.score("forget(key); get_next();"), (0, false));
        assert_eq!(old_side("Change 10 to 30 in retryDelay"), Some("10"));
        assert!(!contains("100", "10"));
    }
}
