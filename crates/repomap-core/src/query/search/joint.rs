use super::*;

/// Collective support among the strongest candidate files. Keep the first
/// slot stable and limit the contribution of high-degree import hubs.
pub(super) fn select(idx: &Index, ranked: &mut Vec<(u32, Cand, f32)>, opts: &SearchOptions, q: &str) {
    let limit = opts.limit;
    let joint = q.contains(char::is_whitespace) && opts.kind.is_none();
    let cmp = |a: &(u32, Cand, f32), b: &(u32, Cand, f32)| b.2.total_cmp(&a.2).then(a.0.cmp(&b.0)).then(a.1.start.cmp(&b.1.start));
    top(ranked, limit.saturating_mul(6).max(32), cmp);
    let mut seen = HashSet::new();
    ranked.retain_mut(|(file, c, _)| {
        if opts.kind.is_none() {
            c.sym = locate(idx, *file, c, q);
        }
        c.sym.is_none_or(|id| seen.insert(id))
    });
    if !joint || ranked.len() < 2 || limit < 2 {
        ranked.truncate(limit);
        return;
    }
    let peak = ranked[0].2;
    let mut support = HashMap::<u32, f32>::new();
    let mut seeds = HashSet::new();
    for &(file, _, score) in ranked.iter() {
        if !seeds.insert(file) {
            continue;
        }
        let links = idx.file_out[file as usize].iter().chain(&idx.file_in[file as usize]);
        for &e in links.take(128) {
            let edge = &idx.file_edges[e as usize];
            let other = if edge.from == file { edge.to } else { edge.from };
            let degree = idx.file_in[other as usize].len();
            *support.entry(other).or_default() += score / (1.0 + (degree as f32).sqrt());
        }
        if seeds.len() == 4 {
            break;
        }
    }
    let mut used = HashSet::new();
    used.insert(ranked[0].0);
    for (file, _, score) in &mut ranked[1..] {
        if !used.insert(*file) {
            *score *= 0.82;
        } else if let Some(s) = support.get(file) {
            *score = (*score + 0.13 * s.min(peak)).min(peak);
        }
    }
    ranked[1..].sort_unstable_by(cmp);
    ranked.truncate(limit);
}

/// Prefer exact nested units when the query names a member of a chunked
/// container. Never narrow to an arbitrary child on a tie.
pub(super) fn locate(idx: &Index, file: u32, c: &Cand, q: &str) -> Option<u32> {
    let Some(id) = c.sym else {
        let a = idx.symbol_at(file, c.start)?;
        return (idx.symbols[a as usize].end >= c.end).then_some(a);
    };
    let parent = &idx.symbols[id as usize];
    if !parent.kind.is_container() || parent.name.eq_ignore_ascii_case(q) || parent.qualified().eq_ignore_ascii_case(q) {
        return Some(id);
    }
    let mut names = q.split(|ch: char| !ch.is_alphanumeric() && ch != '_').filter(|s| s.len() >= 3);
    let mut found = None;
    for name in names.by_ref().take(128) {
        if let Some(ids) = idx.by_name.get(name).filter(|v| v.len() <= 64) {
            for &child in ids {
                if idx.symbols[child as usize].parent == Some(id) {
                    if found.is_some_and(|old| old != child) {
                        return Some(id);
                    }
                    found = Some(child);
                }
            }
        }
    }
    found.or(Some(id))
}
