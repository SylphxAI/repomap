//! A short change request can name an API while leaving its consumers
//! implicit. Recover tightly coupled callers missing from the lexical pool.
use super::*;

type Row = (u32, Cand, f32);

pub(super) fn expand(index: &Index, body: &str, opts: &SearchOptions, ranked: &mut Vec<Row>) {
    if opts.path.is_some() || opts.kind.is_some() || opts.limit < 2 || ranked.is_empty() {
        return;
    }
    let named: HashSet<_> = body
        .split(|c: char| !c.is_alphanumeric() && c != '_')
        .filter(|s| s.len() >= 3 && (s.contains('_') || s.bytes().any(|c| c.is_ascii_uppercase())))
        .collect();
    if named.is_empty() {
        return;
    }
    let seeds: Vec<_> = ranked
        .iter()
        .take(5)
        .filter_map(|(_, c, _)| c.sym)
        .filter(|&id| {
            let name = &index.symbols[id as usize].name;
            named.contains(name.as_str()) && index.named(name).is_some_and(|ids| ids.len() == 1)
        })
        .collect();
    if seeds.is_empty() {
        return;
    }
    let first = ranked[0].2;
    if !first.is_finite() || first <= 0. {
        return;
    }
    let ceiling = first.next_down();
    let mut boosts = HashMap::<u32, f32>::new();
    for target in seeds {
        let edges = &index.sym_in[target as usize];
        if edges.len() > 32 {
            continue;
        }
        let origin = index.symbols[target as usize].file;
        let mut callers = Vec::new();
        for &e in edges {
            let caller = index.sym_edges[e as usize].from;
            let s = &index.symbols[caller as usize];
            let f = &index.files[s.file as usize];
            if s.file != origin && !f.is_test && f.role == crate::index::Role::Core && !callers.contains(&caller) {
                callers.push(caller);
            }
        }
        if callers.len() > 4 {
            continue;
        }
        let score = first * 0.6 / (callers.len() as f32).sqrt().max(1.);
        for id in callers {
            let v = boosts.entry(id).or_default();
            *v = v.max(score);
        }
    }
    if boosts.is_empty() {
        return;
    }
    for (pos, (_, c, score)) in ranked.iter_mut().enumerate() {
        if let Some(value) = c.sym.and_then(|id| boosts.remove(&id)) {
            if pos > 0 {
                *score = score.max(value.min(ceiling));
            }
        }
    }
    for (id, score) in boosts {
        let s = &index.symbols[id as usize];
        ranked.push((s.file, Cand { start: s.start, end: s.end, sym: Some(id), score, matched: Vec::new() }, score.min(ceiling)));
    }
    ranked[1..]
        .sort_unstable_by(|a, b| b.2.total_cmp(&a.2).then(a.0.cmp(&b.0)).then(a.1.start.cmp(&b.1.start)).then(a.1.sym.cmp(&b.1.sym)));
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn named_change_reaches_the_caller_beyond_the_candidate_cutoff() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("core.py"), "def reserve_slot(x):\n    return x\n").unwrap();
        std::fs::write(dir.path().join("mail.py"), "from core import reserve_slot\ndef dispatch(x):\n    return reserve_slot(x)\n")
            .unwrap();
        let index = Index::build(dir.path(), &crate::BuildOptions { use_cache: false, ..Default::default() }).unwrap();
        let api = index.named("reserve_slot").unwrap()[0];
        let definition = &index.symbols[api as usize];
        let request = "reserve_slot argument";
        let mut rows = vec![(definition.file, Cand { start: 1, end: 2, sym: Some(api), score: 1., matched: vec![] }, 1.)];
        let restricted = SearchOptions { path: Some("core.py".into()), ..Default::default() };
        expand(&index, request, &restricted, &mut rows);
        assert_eq!(rows.len(), 1);
        expand(&index, request, &SearchOptions::default(), &mut rows);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].1.sym, Some(api));
        assert_eq!(index.symbols[rows[1].1.sym.unwrap() as usize].name, "dispatch");
        expand(&index, request, &SearchOptions::default(), &mut rows);
        assert_eq!(rows.len(), 2);
    }
}
