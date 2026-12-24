//! Narrow an edit request to a statement only with explicit source evidence.
//! The symbol and the write anchor always retain the complete declaration.
use super::*;
mod evidence;
pub(super) type Sources = HashMap<u32, Option<String>>;
pub(super) fn refine(index: &Index, q: &str, terms: &crate::qterms::QueryTerms, hits: &mut Vec<SearchHit>, report: bool, limit: usize) {
    let mut files = Sources::new();
    let alternatives = narrow(index, q, hits, &mut files);
    if intent::request(q).is_some() {
        focus::expand(index, q, hits, limit, &mut files);
    } else if report && !alternatives.is_empty() {
        // A quoted operand can be evidence for a failing operation but not
        // for its repair. Keep its owner, and offer at most one inspection
        // site per file, after the first three results, in score order.
        let mut seen = HashSet::new();
        let mut inserts = vec![];
        for (rank, start, end) in alternatives {
            let slot = (rank + 1).max(3).min(hits.len());
            if slot + inserts.len() >= limit || inserts.len() == 2 {
                break;
            }
            let h = &hits[rank];
            if hits.iter().any(|v| v.file == h.file && (v.start, v.end) == (start, end)) || !seen.insert(h.file.as_str()) {
                continue;
            }
            let mut site = inspection(h, start, end);
            site.score = hits[slot - 1].score;
            inserts.push((slot, site));
        }
        for (slot, site) in inserts.into_iter().rev() {
            hits.insert(slot, site);
        }
        hits.truncate(limit);
    } else if limit > 1 && report {
        if let Some((rank, site)) = operation(index, q, terms, hits, &mut files) {
            hits.insert(rank + 1, site);
            hits.truncate(limit);
        }
    }
}

fn narrow(index: &Index, q: &str, hits: &mut [SearchHit], files: &mut Sources) -> Vec<(usize, u32, u32)> {
    let mut alternatives = vec![];
    let request = intent::request(q);
    if request.is_none() && q.len() <= 128 && !q.contains(['\n', '\r']) {
        return alternatives;
    }
    let evidence = evidence::Evidence::new(request.unwrap_or_else(|| q.lines().next().unwrap_or(q)), q);
    let positions = lines::locations(q);
    if !evidence.useful() && positions.is_empty() {
        return alternatives;
    }
    for (rank, h) in hits.iter_mut().take(10).enumerate() {
        let Some(id) = h.id else { continue };
        let sym = &index.symbols[id as usize];
        if sym.end <= sym.start || sym.kind.is_container() {
            continue;
        }
        let f = &index.files[sym.file as usize];
        if f.lang.is_none() {
            continue;
        }
        let Some(src) = files.entry(sym.file).or_insert_with(|| index.verified_source(sym.file).ok()) else {
            continue;
        };
        let Some(body) = src.get(sym.bytes.clone()) else { continue };
        let mut best = (0, 0, false);
        let mut tied = false;

        for (i, line) in body.split_inclusive('\n').enumerate() {
            if i == 0 || line.trim().is_empty() || line.trim_start().starts_with('#') || line.trim_start().starts_with("//") {
                continue;
            }
            let line_no = sym.start + i as u32;
            let named = positions.iter().any(|p| p.line == line_no && p.matches(&h.file));
            let (weight, explicit) = if named { (usize::MAX, true) } else { evidence.score(line) };
            if weight > best.0 {
                best = (weight, line_no, explicit);
                tied = false;
            } else if best.0 == weight {
                tied = true;
            }
        }
        if best.0 == 0 || tied {
            continue;
        }
        if let Some((end, predicate)) = f.sites.span(best.1).filter(|(end, _)| *end <= sym.end) {
            let span = (best.1, end);
            if request.is_none() && best.2 && best.0 != usize::MAX {
                alternatives.push((rank, span.0, span.1));
            } else if (!predicate || best.2) && (span.0 == span.1 || request.is_some() || best.2) {
                (h.start, h.end) = span;
            }
        }
    }
    alternatives
}

// A second location describes an operation inside a declaration.
// The broader declaration remains the primary target. Offer at most one
// alternative and require a copied line outside the first three results.
fn operation(
    index: &Index,
    q: &str,
    qt: &crate::qterms::QueryTerms,
    hits: &[SearchHit],
    files: &mut Sources,
) -> Option<(usize, SearchHit)> {
    let title = query_words(&qt.head);
    let names: HashSet<_> = qt
        .idents
        .iter()
        .map(String::as_str)
        .chain(
            q.match_indices('(')
                .take(128)
                .filter_map(|(i, _)| q[..i].rsplit(|c: char| !c.is_alphanumeric() && c != '_').next())
                .filter(|s| s.len() >= 3),
        )
        .collect();
    for (rank, h) in hits.iter().take(10).enumerate() {
        let Some(id) = h.id else { continue };
        let sym = &index.symbols[id as usize];
        if sym.end <= sym.start || sym.end - sym.start > 3000 || h.start != sym.start || h.end != sym.end {
            continue;
        }
        let f = &index.files[sym.file as usize];
        if f.lang.is_none() {
            continue;
        }
        let Some(src) = files.entry(sym.file).or_insert_with(|| index.verified_source(sym.file).ok()) else {
            continue;
        };
        let Some(body) = src.get(sym.bytes.clone()) else { continue };

        let mut peak = 0;
        let mut top = None;
        for (i, line) in body.split_inclusive('\n').enumerate() {
            let t = line.trim();
            if i == 0 || t.len() < 4 || t.starts_with('#') || t.starts_with("//") {
                continue;
            }
            let copied = t.len() > 8 && q.contains(t);
            let code: usize =
                t.split(|c: char| !c.is_alphanumeric() && c != '_').filter(|w| names.contains(w)).map(|s| s.len().min(16)).sum();
            if !copied && (rank >= 3 || code < 4) {
                continue;
            }
            let words = query_words(t);
            let coverage: usize = words.iter().filter(|w| title.contains(w)).map(|w| w.len().min(16)).sum();
            let score = 1000 * usize::from(copied) + code + coverage;
            if score > peak {
                top = Some(sym.start + i as u32);
                peak = score;
            } else if score == peak {
                top = None
            }
        }
        let Some(start) = top else { continue };
        let Some((end, _)) = f.sites.span(start) else { continue };
        if start != end {
            continue;
        }
        return Some((rank, inspection(h, start, end)));
    }
    None
}

fn inspection(h: &SearchHit, start: u32, end: u32) -> SearchHit {
    SearchHit {
        id: h.id,
        scip: None,
        file: h.file.clone(),
        start,
        end,
        symbol: h.symbol.clone(),
        score: h.score,
        snippet: vec![],
        matched: h.matched.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_statement_preserves_its_owner_and_rejects_stale_bytes() {
        let tmp = tempfile::tempdir().unwrap();
        let p = tmp.path().join("render.py");
        let src="def render(data):\n    check(data)\n    result = format_currency(\n        data.amount,\n        data.locale)\n    return result\n";
        std::fs::write(&p, src).unwrap();
        let i = Index::build(tmp.path(), &crate::BuildOptions { use_cache: false, ..Default::default() }).unwrap();
        let ask = |q: &str| {
            let h = i.search(q, &SearchOptions::default()).hits.remove(0);
            let s = h.symbol.unwrap();
            (h.start, h.end, s.line, s.end)
        };
        assert_eq!(ask("render"), (1, 6, 1, 6));
        assert_eq!(ask("Fix format_currency in render"), (3, 5, 1, 6));
        assert_eq!(ask("render format_currency\nSomething changed while formatting."), (1, 6, 1, 6));
        assert_eq!(ask("render format_currency\nSee render.py:3"), (3, 5, 1, 6));
        std::fs::write(p, src.replace("check", "verify")).unwrap();
        assert_eq!(ask("Fix format_currency in render"), (1, 6, 1, 6));
    }

    #[test]
    fn copied_operation_retains_its_declaration_and_budget() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("money.py");
        let src = "def render(data):\n    result = format_currency(data)\n    return result\n";
        std::fs::write(&path, src).unwrap();
        let i = Index::build(tmp.path(), &crate::BuildOptions { use_cache: false, ..Default::default() }).unwrap();
        let q = "render fails\nExample from a trace\nresult = format_currency(data)";
        let results = i.search(q, &SearchOptions::default());
        assert_eq!((results.hits[0].start, results.hits[0].end), (1, 3));
        assert_eq!((results.hits[1].start, results.hits[1].end), (2, 2));
        assert_eq!(results.hits[0].id, results.hits[1].id);
        assert_eq!(i.search(q, &SearchOptions { limit: 1, ..Default::default() }).hits.len(), 1);
        std::fs::write(path, src.replace("result", "other")).unwrap();
        assert!(i.search(q, &SearchOptions::default()).hits.iter().all(|h| h.start != 2));
    }

    #[test]
    fn quoted_operations_in_different_files_keep_both_owners_and_fit_the_limit() {
        let tmp = tempfile::tempdir().unwrap();
        for name in ["load", "ship"] {
            let src = format!("def {name}(data):\n    value = try_{name}(data)\n    return value\n");
            std::fs::write(tmp.path().join(format!("{name}.py")), src).unwrap();
        }
        let index = Index::build(tmp.path(), &crate::BuildOptions { use_cache: false, ..Default::default() }).unwrap();
        let q = "load and ship fail\nFails with `try_load` and `try_ship` in this order";
        for n in 2..=4 {
            let hits = index.search(q, &SearchOptions { limit: n, ..Default::default() }).hits;
            assert_eq!(hits.len(), n);
            assert_ne!(hits[0].file, hits[1].file);
            for (p, h) in hits.iter().enumerate() {
                assert_eq!(h.file, hits[p % 2].file);
                assert_eq!((h.start, h.end), if p < 2 { (1, 3) } else { (2, 2) });
            }
        }
    }
}
