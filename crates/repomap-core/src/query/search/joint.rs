use super::*;

/// Collective support among the strongest candidate files. Keep the first
/// slot stable and limit the contribution of high-degree import hubs.
pub(super) fn select(idx: &Index, ranked: &mut Vec<(u32, Cand, f32)>, opts: &SearchOptions, q: &str) {
    let limit = opts.limit;
    let report = q.len() > 128 || q.contains(['\n', '\r']);
    let edit = report || intent::request(q).is_some();
    let joint = (edit || idx.bm25.chunks.len() > 65_536) && q.contains(char::is_whitespace) && opts.kind.is_none();
    let cmp = |a: &(u32, Cand, f32), b: &(u32, Cand, f32)| b.2.total_cmp(&a.2).then(a.0.cmp(&b.0)).then(a.1.start.cmp(&b.1.start));
    top(ranked, if joint { limit.saturating_mul(5).max(32) } else { limit.saturating_add(8) }, cmp);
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
    let mut paired = HashMap::<u32, f32>::new();
    if report && std::env::var("REPOMAP_TUNE").as_deref() == Ok("lines=8") {
        let history = idx.history.get_or_init(|| crate::index::history(idx));
        let mut voters = HashSet::new();
        for &(file, _, score) in ranked.iter() {
            if !voters.insert(file) {
                continue;
            }
            for &(to, count) in history.get(&file).into_iter().flatten().filter(|(_, n)| *n >= 2).take(8) {
                *paired.entry(to).or_default() += score * (count as f32).sqrt().min(3.0) / 3.0;
            }
            if voters.len() == 3 {
                break;
            }
        }
    }
    let mut used = HashSet::new();
    used.insert(ranked[0].0);
    for (file, _, score) in &mut ranked[1..] {
        if !used.insert(*file) {
            if edit {
                *score *= if report { 0.58 } else { 0.82 };
            }
        } else {
            if let Some(s) = support.get(file) {
                *score = (*score + 0.13 * s.min(peak)).min(peak);
            }
            if let Some(s) = paired.get(file) {
                *score = (*score + 0.25 * s.min(peak)).min(peak);
            }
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
        if let Some(ids) = idx.named(name).filter(|v| v.len() <= 64) {
            for &child in ids.iter() {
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
