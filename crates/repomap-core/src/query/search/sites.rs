//! Narrow an edit request to a statement only with explicit source evidence.
//! The symbol and the write anchor always retain the complete declaration.
use super::*;
use tree_sitter::{Node, Parser};

fn statement(kind: &str) -> bool {
    matches!(
        kind,
        "return_statement"
            | "expression_statement"
            | "let_declaration"
            | "variable_declaration"
            | "lexical_declaration"
            | "short_var_declaration"
            | "assignment_statement"
            | "raise_statement"
            | "throw_statement"
            | "assert_statement"
            | "field_declaration"
            | "pair"
            | "match_arm"
            | "property_signature"
            | "public_field_definition"
            | "const_item"
            | "use_declaration"
            | "import_statement"
            | "import_from_statement"
            | "import_declaration"
            | "decorator"
            | "attribute_item"
            | "return_expression"
            | "call_expression"
            | "call"
            | "assignment"
            | "augmented_assignment"
    )
}

fn enclosing(mut node: Node, range: std::ops::Range<usize>) -> Option<(u32, u32)> {
    loop {
        if node.start_byte() < range.start || node.end_byte() > range.end || node.has_error() {
            return None;
        }
        if statement(node.kind()) {
            return Some((
                node.start_position().row as u32 + 1,
                node.end_position().row as u32 + u32::from(node.end_position().column > 0),
            ));
        }
        node = node.parent()?;
    }
}

type Sources = HashMap<u32, Option<(String, Option<tree_sitter::Tree>)>>;
pub(super) fn refine(index: &Index, q: &str, terms: &crate::qterms::QueryTerms, hits: &mut Vec<SearchHit>, report: bool, limit: usize) {
    let mut files = Sources::new();
    narrow(index, q, hits, &mut files);
    if limit > 1 && (report || intent::request(q).is_some()) {
        if let Some((rank, site)) = operation(index, q, terms, hits, &mut files) {
            hits.insert(rank + 1, site);
            hits.truncate(limit);
        }
    }
}

fn narrow(index: &Index, q: &str, hits: &mut [SearchHit], files: &mut Sources) {
    let request = intent::request(q);
    if request.is_none() && q.len() <= 128 && !q.contains(['\n', '\r']) {
        return;
    }
    let terms = query_words(request.unwrap_or_else(|| q.lines().next().unwrap_or(q)));
    let positions = lines::locations(q);
    if terms.len() < 2 && positions.is_empty() {
        return;
    }
    for h in hits.iter_mut().take(10) {
        let Some(id) = h.id else { continue };
        let sym = &index.symbols[id as usize];
        if sym.end <= sym.start || sym.kind.is_container() {
            continue;
        }
        let f = &index.files[sym.file as usize];
        let Some(lang) = f.lang else { continue };
        let Some((src, parsed)) = files.entry(sym.file).or_insert_with(|| index.verified_source(sym.file).ok().map(|s| (s, None))) else {
            continue;
        };
        let Some(body) = src.get(sym.bytes.clone()) else { continue };
        let mut best = (0, 0, 0);
        let mut tied = false;
        let mut pos = sym.bytes.start;
        for (i, line) in body.split_inclusive('\n').enumerate() {
            let offset = pos;
            pos += line.len();
            if i == 0 || line.trim().is_empty() || line.trim_start().starts_with('#') || line.trim_start().starts_with("//") {
                continue;
            }
            let line_no = sym.start + i as u32;
            let named = positions.iter().any(|p| p.line == line_no && p.matches(&h.file));
            let low = line.to_ascii_lowercase();
            let matched = terms.iter().filter(|w| low.contains(w.as_str())).collect::<Vec<_>>();
            let strong = matched.iter().any(|w| w.contains('_') || w.len() >= 10);
            if !named && matched.len() < 2 && !strong {
                continue;
            }
            let weight = if named { usize::MAX } else { matched.iter().map(|w| w.len().min(16)).sum() };
            if weight > best.0 {
                let start = offset + line.len() - line.trim_start().len();
                best = (weight, start, offset + line.trim_end().len());
                tied = false;
            } else if best.0 == weight {
                tied = true;
            }
        }
        if best.0 == 0 || tied {
            continue;
        }
        if parsed.is_none() {
            let mut parser = Parser::new();
            if parser.set_language(&lang.grammar()).is_err() {
                continue;
            }
            *parsed = parser.parse(src.as_bytes(), None);
        }
        if let Some(span) = parsed
            .as_ref()
            .and_then(|t| t.root_node().named_descendant_for_byte_range(best.1, best.2))
            .and_then(|n| enclosing(n, sym.bytes.clone()))
        {
            // A unique matching line in a long report does not localize
            // the rest of a multiline expression. Keep the enclosing unit
            // unless the caller supplied a location or a direct edit request.
            if span.0 == span.1 || request.is_some() || best.0 == usize::MAX {
                (h.start, h.end) = span;
            }
        }
    }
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
        let Some(lang) = f.lang else { continue };
        let Some((src, tree)) = files.entry(sym.file).or_insert_with(|| index.verified_source(sym.file).ok().map(|s| (s, None))) else {
            continue;
        };
        let Some(body) = src.get(sym.bytes.clone()) else { continue };
        let mut offset = sym.bytes.start;
        let mut peak = 0;
        let mut top = None;
        for (i, line) in body.split_inclusive('\n').enumerate() {
            let start = offset + line.len() - line.trim_start().len();
            offset += line.len();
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
                top = Some((start, start + t.len()));
                peak = score;
            } else if score == peak {
                top = None
            }
        }
        let Some((a, b)) = top else { continue };
        if tree.is_none() {
            let mut parser = Parser::new();
            if parser.set_language(&lang.grammar()).is_err() {
                continue;
            }
            *tree = parser.parse(src.as_bytes(), None);
        }
        let Some((start, end)) =
            tree.as_ref().and_then(|t| t.root_node().named_descendant_for_byte_range(a, b)).and_then(|n| enclosing(n, sym.bytes.clone()))
        else {
            continue;
        };
        if start != end {
            continue;
        }
        return Some((
            rank,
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
            },
        ));
    }
    None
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
}
