//! Bounded inspection proposals; coordinates here and on the wire are 1-based,
//! inclusive. These ranges are for ranking, not verified edit boundaries.
use super::{ratio, File, Index, Terms};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

const SINGLE: usize = 26;
const MULTI: usize = 10;
const SPAN: usize = 10;
const SAMPLE: usize = 1536;

fn prefix(s: &str) -> &str {
    &s[..s.floor_char_boundary(s.len().min(512))]
}
fn indent(s: &str) -> usize {
    s.len() - s.trim_start().len()
}

// A continuation may start before the matching line. Try each nearby start,
// stopping at the first balanced line that doesn't ask for a continuation.
fn statement(src: &[&str], start: usize) -> Option<usize> {
    let mut depth = 0;
    for i in start..src.len().min(start + SPAN) {
        let s = prefix(src[i]).trim();
        if s.is_empty() {
            break;
        }
        let mut quote = None;
        let mut escaped = false;
        for c in s.chars() {
            if escaped {
                escaped = false;
                continue;
            }
            if c == '\\' {
                escaped = true;
                continue;
            }
            if let Some(q) = quote {
                if c == q {
                    quote = None;
                }
            } else {
                match c {
                    '\'' | '"' | '`' => quote = Some(c),
                    '(' | '[' | '{' => depth += 1,
                    ')' | ']' | '}' => depth -= 1,
                    _ => (),
                }
            }
        }
        if depth < 0 {
            break;
        }
        let chained = src.get(i + 1).is_some_and(|s| s.trim_start().starts_with('.'));
        if depth == 0 && !chained && !s.ends_with(['=', '+', '-', '*', '/', '&', '|', '\\', '.']) {
            return (i > start).then_some(i);
        }
    }
    None
}

fn proximity(distance: usize) -> f64 {
    ratio(1., 1. + distance as f64)
}

// Site priors describe the *original* search response, not training labels.
#[derive(Default)]
struct Prior {
    inside: f64,
    start: f64,
    exact: f64,
    snippet: f64,
    near: f64,
    near_start: f64,
}
impl Prior {
    fn at(file: &File, a: usize, b: usize) -> Self {
        let mut p = Self::default();
        for &(rank, h) in &file.hits {
            let (lo, hi) = (h.start as usize, h.end as usize);
            let w = proximity(rank);
            if lo <= a && b <= hi {
                p.inside = p.inside.max(w);
            }
            if a == lo {
                p.start = p.start.max(w);
            }
            if (lo, hi) == (a, b) {
                p.exact = p.exact.max(w);
            }
            p.near_start = p.near_start.max(proximity(a.abs_diff(lo)));
            for &(n, _) in &h.snippet {
                let n = n as usize;
                if (a..=b).contains(&n) {
                    p.snippet = p.snippet.max(w);
                }
                p.near = p.near.max(proximity(n.abs_diff(n.clamp(a, b))));
            }
        }
        p
    }
}

struct Source<'a> {
    src: Vec<&'a str>,
    terms: &'a Terms,
    masks: BTreeMap<usize, u64>,
}
impl Source<'_> {
    fn mask(&mut self, a: usize, b: usize) -> u64 {
        (a..=b.min(self.src.len() - 1)).fold(0, |all, i| all | *self.masks.entry(i).or_insert_with(|| self.terms.scan(prefix(self.src[i]))))
    }

    fn features(&mut self, index: &Index, file: &File, a: usize, b: usize) -> Value {
        let prior = Prior::at(file, a, b);
        let q = self.terms;
        let direct = self.mask(a, b);
        let before = self.mask(a.saturating_sub(3).max(1), a - 1);
        let after = self.mask(b + 1, b + 3);
        let span = b + 1 - a;
        let owner = index.symbol_at(file.id, a as u32).map(|id| &index.symbols[id as usize]);
        let name = owner.map_or(0, |s| q.scan(&s.name));
        let source = &self.src;
        let left = prefix(source[a]);
        let right = prefix(source[b]).trim_end();
        let text = source[a..=b].iter().map(|s| prefix(s)).collect::<Vec<_>>().join("\n");
        let len = text.trim().len();
        let words = text.split_whitespace().count();
        let copied = source[a..=b].iter().any(|s| {
            let s = prefix(s).trim();
            s.len() >= 8 && q.literal(s)
        });
        let punctuation = text.bytes().filter(u8::is_ascii_punctuation).count();
        let previous = source[a - 1];
        let next = source.get(b + 1).copied().unwrap_or("");
        json!({
            "span": span, "position": ratio(a as f64,(source.len()-1) as f64),
            "width": len, "words": words, "indent": indent(left),
            "indent_in": indent(left) as i64 - indent(previous) as i64,
            "indent_out": indent(next) as i64 - indent(left) as i64,
            "blank_before": previous.trim().is_empty() as u8, "blank_after": next.trim().is_empty() as u8,
            "punctuation": ratio(punctuation as f64,len as f64),
            "numeric": text.bytes().any(|c| c.is_ascii_digit()) as u8,
            "quoted": text.contains(['\'', '"','`']) as u8,
            "equals": text.contains('=') as u8, "paren": text.contains('(') as u8,
            "operator": text.contains(['+', '-', '*', '/', '&', '|', '!', '>', '<', '%']) as u8,
            "opens": right.ends_with(['{', '[','(',':']) as u8, "terminator": right.ends_with([';',')',']',',']) as u8,
            "query": q.weight(direct), "matches": direct.count_ones(), "density": ratio(q.weight(direct), (words as f64+1.).sqrt()),
            "title": q.weight(direct & q.title), "identifier": q.weight(direct & q.identifiers), "copied": copied as u8,
            "before": q.weight(before), "after": q.weight(after), "window": q.weight(direct | before | after),
            "unique": q.weight(direct & !(before | after)), "owner": q.weight(name),
            "declaration": owner.is_some_and(|s| s.start as usize == a) as u8,
            "owner_span": owner.map_or(0,|s| s.end - s.start + 1),
            "owner_offset": owner.map_or(0.,|s| ratio((a-s.start as usize) as f64, (s.end - s.start + 1) as f64)),
            "inside": prior.inside, "hit_start": prior.start, "exact_site": prior.exact, "snippet": prior.snippet,
            "near_snippet": prior.near, "near_start": prior.near_start,
        })
    }
}

pub(super) fn candidates(index: &Index, file: &File, q: &Terms) -> Vec<Value> {
    let Ok(body) = index.verified_source(file.id) else { return vec![] };
    let src: Vec<_> = std::iter::once("").chain(body.lines()).collect();
    let n = src.len() - 1;
    let mut source = Source { src, terms: q, masks: BTreeMap::new() };
    let mut pool = BTreeSet::new();
    let mut ranges = Vec::new();
    // Always retain neighborhoods of hit starts and non-contiguous snippets.
    for &(_, h) in file.hits.iter().take(8) {
        let (a, b) = (h.start as usize, h.end as usize);
        if a >= 1 && a < b && b <= n && b - a < SPAN {
            ranges.push((a, b));
        }
        for line in std::iter::once(h.start).chain(h.snippet.iter().map(|p| p.0)) {
            let i = line as usize;
            pool.extend(i.saturating_sub(8).max(1)..=n.min(i + 12));
        }
    }
    // Search a bounded sample outside the snippets too. Keep space around
    // strong matches even when the changed expression has no shared tokens.
    let mut evidence = Vec::new();
    for i in (1..=n).step_by(n.div_ceil(SAMPLE).max(1)) {
        let mask = source.mask(i, i);
        if mask != 0 {
            evidence.push((q.weight(mask), i));
        }
    }
    evidence.sort_by(|a, b| b.0.total_cmp(&a.0));
    for &(_, i) in evidence.iter().take(16) {
        pool.extend(i.saturating_sub(3).max(1)..=n.min(i + 3));
    }
    let mut singles = Vec::new();
    for i in pool {
        if source.src[i].trim().is_empty() {
            continue;
        }
        let direct = source.mask(i, i);
        let window = source.mask(i.saturating_sub(2).max(1), i + 2);
        let p = Prior::at(file, i, i);
        let priority = 2. * q.weight(direct) + q.weight(window) + 0.6 * p.near + 0.4 * p.near_start + 0.25 * p.inside + p.exact;
        singles.push((priority, i));
    }
    singles.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut chosen = Vec::new();
    for (_, i) in singles.into_iter().take(SINGLE) {
        chosen.push((i, i));
        for a in (i.saturating_sub(SPAN - 1).max(1)..=i).rev() {
            if let Some(b) = statement(&source.src, a).filter(|&b| b >= i) {
                if !ranges.contains(&(a, b)) {
                    ranges.push((a, b));
                }
            }
        }
    }
    let mut seen = BTreeSet::new();
    chosen.extend(ranges.into_iter().filter(|r| seen.insert(*r)).take(MULTI));
    chosen.into_iter().map(|(a, b)| json!({"start":a, "end":b, "x": source.features(index,file,a,b)})).collect()
}
