//! Recover API references that lose their scope when tokenized for search.
//! Work only on reports; use the existing exact-name postings and file graph,
//! not source reads or the lazily loaded symbol graph.
use super::*;
use crate::index::Role;
use crate::qterms::QueryTerms;

type Row = (u32, Cand, f32);

#[derive(Clone, Copy)]
struct Anchor {
    id: u32,
    qualified: bool,
    title: bool,
}

// A qualified call is a single piece of evidence. Never reinterpret its
// components as separate unqualified calls if the scope doesn't resolve.
fn declarations(index: &Index, q: &str, terms: &QueryTerms, path_ok: impl Fn(u32) -> bool) -> Vec<Anchor> {
    let mut anchors = Vec::new();
    let mut seen = HashSet::new();
    let separator = |c: char| !c.is_alphanumeric() && !matches!(c, '_' | ':' | '.' | '#' | '\\' | '$');
    for (offset, _) in q.match_indices(|c: char| !separator(c)).take(8192) {
        if offset > 0 && !q[..offset].ends_with(separator) {
            continue;
        }
        let token = q[offset..].split(separator).next().unwrap_or_default();
        let name = token.trim_end_matches(['.', ':']);
        let qualified = name.contains(['.', ':', '#', '\\']);
        let call = q[offset + token.len()..].starts_with('(');
        let quoted = q[..offset].ends_with('`') && q[offset + token.len()..].starts_with('`');
        if !qualified && !call && !quoted && !terms.idents.iter().any(|i| i == name) {
            continue;
        }
        // Stay within the mounted index's identifier postings. Reject path
        // fragments, line numbers and accidental scopes such as URLs.
        let leaf = name.rsplit(['.', ':', '#', '\\']).next().unwrap_or_default();
        if !(3..=64).contains(&leaf.len())
            || name.len() > 200
            || !name.is_ascii()
            || name.contains('$')
            || name.starts_with(['.', ':', '#', '\\'])
            || q[..offset].ends_with('/')
            || q[offset + token.len()..].starts_with('/')
            || STOPWORDS.contains(&leaf)
            || !seen.insert(name)
        {
            continue;
        }
        if seen.len() > 64 {
            break;
        }
        let Some(id) = exact::definition(index, name, |_, s| index.files[s.file as usize].role == Role::Core) else { continue };
        let sym = &index.symbols[id as usize];
        if path_ok(sym.file) && (qualified || sym.owner.is_none()) {
            anchors.push(Anchor { id, qualified, title: offset < terms.head.len() });
        }
    }
    anchors
}

// Only the first occurrence of a file receives a vote. Repetition in a
// traceback is not corroboration. A direct dependency on a second named API
// is independent evidence, unlike proximity to an arbitrary high-ranked file.
pub(super) fn refine(index: &Index, q: &str, terms: &QueryTerms, rows: &mut Vec<Row>, path_ok: impl Fn(u32) -> bool) {
    let Some(&(_, _, high)) = rows.first() else { return };
    if high <= 0. || !high.is_finite() {
        return;
    }
    let anchors = declarations(index, q, terms, path_ok);
    let mut files = HashMap::<u32, Anchor>::new();
    for a in anchors {
        let file = index.symbols[a.id as usize].file;
        let prev = files.entry(file).or_insert(a);
        if (a.qualified, a.title) > (prev.qualified, prev.title) {
            *prev = a;
        }
    }
    if files.len() < 2 && !files.values().any(|a| a.qualified) {
        return;
    }
    let mut positions = HashMap::new();
    for (pos, &(file, _, _)) in rows.iter().enumerate() {
        positions.entry(file).or_insert(pos);
    }
    let locations = lines::locations(q);
    for (&file, &anchor) in &files {
        let n = file as usize;
        let linked = index.file_out[n].iter().chain(&index.file_in[n]).take(256).any(|&edge| {
            let e = &index.file_edges[edge as usize];
            let other = if e.from == file { e.to } else { e.from };
            other != file && files.contains_key(&other)
        });
        if !anchor.qualified && !linked && !anchor.title {
            continue;
        }
        let id = anchor.id;
        let s = &index.symbols[id as usize];
        let candidate = || Cand { start: s.start, end: s.end, sym: Some(id), score: 0., matched: vec![] };
        let floor = high * if anchor.qualified { 0.45 } else { 0.20 };
        let Some(&pos) = positions.get(&file) else {
            if anchor.qualified || (linked && anchor.title) {
                rows.push((file, candidate(), floor));
            }
            continue;
        };
        if pos > 0 {
            let bonus = if anchor.qualified { 0.5 } else { 0.15 } + if linked { 0.25 } else { 0. };
            rows[pos].2 = (rows[pos].2 * (1. + bonus)).max(floor).min(high.next_down());
        }
        if !anchor.qualified || locations.iter().any(|l| l.matches(&index.files[n].path)) {
            continue;
        }
        if let Some(other) = rows.iter().position(|(_, c, _)| c.sym == Some(id)) {
            if other != pos {
                let (left, right) = rows.split_at_mut(other);
                std::mem::swap(&mut left[pos].1, &mut right[0].1);
            }
        } else {
            rows[pos].1 = candidate();
        }
    }
    rows[1..].sort_by(|a, b| b.2.total_cmp(&a.2).then(a.0.cmp(&b.0)));
}
