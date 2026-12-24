//! Opt-in comparator for query::search. No I/O, index access or hit mutation.
use super::{top, SearchHit, STOPWORDS};
use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};

// Keep whole identifiers as well as snake/camel parts and short literals.
fn words(text: &str, mut emit: impl FnMut(&str)) {
    for name in text.split(|c: char| !c.is_alphanumeric() && c != '_').filter(|w| !w.is_empty()) {
        emit(name);
        for part in name.split('_').filter(|p| !p.is_empty()) {
            let mut start = 0;
            let bytes = part.as_bytes();
            for i in 1..bytes.len() {
                if bytes[i].is_ascii_uppercase()
                    && (bytes[i - 1].is_ascii_lowercase() || bytes.get(i + 1).is_some_and(u8::is_ascii_lowercase))
                {
                    emit(&part[start..i]);
                    start = i;
                }
            }
            if start != 0 || part.len() != name.len() {
                emit(&part[start..]);
            }
        }
    }
}

/// `file` is the complete, already verified source split with `str::lines`.
/// Return individual 1-based locations, strongest first; never pad with context.
pub(super) fn select(hit: &SearchHit, file: &[&str], query: &str) -> Vec<u32> {
    let Some(from) = hit.start.checked_sub(1) else { return vec![] };
    let Some(body) = file.get(from as usize..hit.end as usize) else { return vec![] };
    let Some(first) = body.iter().position(|s| !s.trim().is_empty()) else { return vec![] };
    let first = hit.start + first as u32;
    let mut ids = HashMap::new();
    words(query, |word| {
        let key = word.to_ascii_lowercase();
        if !STOPWORDS.contains(&key.as_str()) {
            let id = ids.len();
            ids.entry(key).or_insert(id);
        }
    });
    if ids.is_empty() {
        return vec![];
    }

    // One posting per (line, query term), regardless of repetition on either side.
    let mut last = vec![0; ids.len()];
    let mut df = vec![0u64; ids.len()];
    let mut postings = Vec::new();
    let mut key = String::new();
    for (i, line) in body.iter().enumerate() {
        let n = hit.start + i as u32;
        let text = line.trim_start();
        if ["//", "#", "/*", "* ", "-- "].iter().any(|prefix| text.starts_with(prefix)) {
            continue;
        }
        words(text, |word| {
            key.clear();
            key.push_str(word);
            key.make_ascii_lowercase();
            if let Some(&id) = ids.get(&key) {
                if last[id] != n {
                    last[id] = n;
                    df[id] += 1;
                    postings.push((n, id));
                }
            }
        });
    }

    let copied: HashSet<_> = query.split(['\n', '`']).map(str::trim).collect();
    let snippets: HashSet<_> = hit.snippet.iter().map(|s| s.0).collect();
    let mut ranked = Vec::new();
    let mut previous = (0, 0u64);
    last.fill(0);
    for row in postings.chunk_by(|a, b| a.0 == b.0) {
        let n = row[0].0;
        let text = file[n as usize - 1].trim();
        let head = hit.symbol.as_ref().map_or(n == first && text.ends_with([':', '{']), |s| s.line == n && s.end > n);
        let mut strength = 0;
        let mut shared = 0;
        for &(_, id) in row {
            let weight = body.len() as u64 / df[id];
            strength += weight;
            if last[id] == n - 1 {
                shared += weight;
            }
            last[id] = n;
        }
        // Independent terms on the preceding line distinguish identical calls in different branches.
        let context = if previous.0 == n - 1 { previous.1.saturating_sub(shared) } else { 0 };
        previous = (n, if head { 0 } else { strength });
        let literal = text.contains(['\'', '"', '`']) || text.bytes().any(|b| b.is_ascii_digit());
        let expr = text.contains(['=', '(', '[', '<', '>', '+', '-', '*', '/', '%', '&', '|', '?', '!']);
        // The snippet always includes the first nonempty line, even for an unrelated definition.
        let snippet = n != first && snippets.contains(&n);
        let code = expr || literal;
        let priority = (code && copied.contains(text), !head, strength, code, literal, context, snippet);
        ranked.push((priority, Reverse(n)));
    }
    top(&mut ranked, 5, |a, b| b.cmp(a));
    ranked.into_iter().map(|(_, Reverse(n))| n).collect()
}
