//! A replacement's destination is not evidence that the old code lives there.
//! Keep the operands as written (including punctuation and short names).

use regex::Regex;
use std::sync::LazyLock;

pub(super) fn old_side(title: &str) -> Option<&str> {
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
pub(super) fn contains(text: &str, needle: &str) -> bool {
    text.match_indices(needle).any(|(i, _)| {
        (!needle.starts_with(ident) || !text[..i].ends_with(ident))
            && (!needle.ends_with(ident) || !text[i + needle.len()..].starts_with(ident))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefer_existing_operand_over_destination_and_substrings() {
        let q = "Replace `get` with `getCachedValue` in load";
        let old = old_side(q).unwrap();
        assert!(contains("obj.get(key)", old));
        assert!(!contains("obj.getCachedValue(key)", old));
        assert!(!contains("forget(key); get_next();", old));
        assert_eq!(old_side("Change 10 to 30 in retryDelay"), Some("10"));
        assert!(!contains("100", "10"));
    }
}
