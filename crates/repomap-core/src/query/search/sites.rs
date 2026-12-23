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

pub(super) fn refine(index: &Index, q: &str, hits: &mut [SearchHit]) {
    let request = intent::request(q);
    if request.is_none() && q.len() <= 128 && !q.contains(['\n', '\r']) {
        return;
    }
    let terms = query_words(request.unwrap_or_else(|| q.lines().next().unwrap_or(q)));
    let positions = lines::locations(q);
    if terms.len() < 2 && positions.is_empty() {
        return;
    }
    let mut files = HashMap::new();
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
}
