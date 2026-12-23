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
    let mut children = std::cell::OnceCell::new();
    ranked.retain_mut(|(file, c, _)| {
        if opts.kind.is_none() {
            c.sym = locate(idx, *file, c, q, &mut children);
        }
        c.sym.is_none_or(|id| seen.insert(id))
    });
    if !joint || ranked.is_empty() || limit < 2 {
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
            if edit {
                *score *= if report { 0.58 } else { 0.82 };
            }
        } else if let Some(s) = support.get(file) {
            *score = (*score + 0.13 * s.min(peak)).min(peak);
        }
    }
    if let Ok(option) = std::env::var("REPOMAP_TUNE") {
        match option.as_str() {
            "lines=6" => coupled(idx, ranked, 0.25),
            "lines=7" => coupled(idx, ranked, 0.70),
            _ => {}
        }
    }
    ranked[1..].sort_unstable_by(cmp);
    if let Some(body) = intent::request(q) {
        super::callers::expand(idx, body, opts, ranked);
    }
    ranked.truncate(limit);
}

/// Prefer exact nested units when the query names a member of a chunked
/// container. Never narrow to an arbitrary child on a tie.
fn locate(idx: &Index, file: u32, c: &Cand, q: &str, children: &mut std::cell::OnceCell<HashMap<u32, Option<u32>>>) -> Option<u32> {
    let Some(id) = c.sym else {
        let a = idx.symbol_at(file, c.start)?;
        return (idx.symbols[a as usize].end >= c.end).then_some(a);
    };
    let parent = &idx.symbols[id as usize];
    if !parent.kind.is_container() || parent.name.eq_ignore_ascii_case(q) || parent.qualified().eq_ignore_ascii_case(q) {
        return Some(id);
    }
    let table = children.get_or_init(|| {
        let mut found = HashMap::<u32, Option<u32>>::new();
        for name in q.split(|ch: char| !ch.is_alphanumeric() && ch != '_').filter(|s| s.len() >= 3).take(128) {
            if let Some(ids) = idx.named(name).filter(|v| v.len() <= 64) {
                for &child in ids.iter() {
                    if let Some(owner) = idx.symbols[child as usize].parent {
                        let slot = found.entry(owner).or_insert(Some(child));
                        if slot.is_some_and(|v| v != child) {
                            *slot = None;
                        }
                    }
                }
            }
        }
        found
    });
    table.get(&id).copied().flatten().or(Some(id))
}

fn coupled(idx: &Index, rows: &mut [(u32, Cand, f32)], factor: f32) {
    if rows.is_empty() {
        return;
    }
    let mut leads = Vec::new();
    let mut strength = HashMap::<u32, f32>::new();
    let top = rows[0].2;
    for &(id, _, score) in rows.iter() {
        if leads.contains(&id) {
            continue;
        }
        let n = id as usize;
        let f = &idx.files[n];
        let weight = score / top.max(0.0001);
        for &e in idx.file_in[n].iter().chain(&idx.file_out[n]).take(128) {
            let link = &idx.file_edges[e as usize];
            let other = if link.to == id { link.from } else { link.to };
            let pop = (1. + idx.file_in[other as usize].len() as f32).ln();
            let same = f.path.rsplit_once('/').map(|p| p.0) == idx.files[other as usize].path.rsplit_once('/').map(|p| p.0);
            let calls = (1. + link.calls as f32).ln();
            *strength.entry(other).or_default() += weight * (1. + 0.5 * f32::from(same) + calls.min(1.5)) / (1. + pop);
        }
        leads.push(id);
        if leads.len() == 5 {
            break;
        }
    }
    let mut used = HashSet::new();
    for (file, _, score) in rows {
        if !used.insert(*file) || leads.first() == Some(file) {
            continue;
        }
        let support = strength.get(file).copied().unwrap_or_default();
        *score = (*score * (1. + factor * support.min(2.0))).min(top);
    }
}
