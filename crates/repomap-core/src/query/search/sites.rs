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

// Only an actual expression or signature node can supply a smaller range.
// Ignore bare identifiers and comments even if they mention the entire query.
fn focus(tree: &tree_sitter::Tree, src: &str, from: usize, to: usize) -> Option<(u32, u32)> {
    let line = src.get(from..to)?;
    let lead = line.trim_start_matches(|c: char| c.is_whitespace() || matches!(c, '@' | '('));
    let start = to - lead.len();
    let mut probe = tree.root_node().named_descendant_for_byte_range(start, start + 1)?;
    let mut result = None;
    while probe.start_byte() >= from && probe.end_byte() <= to && !probe.has_error() {
        if matches!(
            probe.kind(),
            "call"
                | "comparison_operator"
                | "boolean_operator"
                | "binary_operator"
                | "conditional_expression"
                | "attribute"
                | "keyword_argument"
                | "pair"
                | "assignment"
                | "subscript"
                | "default_parameter"
                | "not_operator"
                | "call_expression"
                | "binary_expression"
        ) {
            let point = probe.start_position().row as u32 + 1;
            result = Some((point, point));
        }
        probe = match probe.parent() {
            Some(v) => v,
            None => break,
        };
    }
    if result.is_some() {
        return result;
    }
    let n = tree.root_node().named_descendant_for_byte_range(from, to)?;
    for field in ["condition", "parameters", "right", "value", "consequence"] {
        if let Some(child) = n.child_by_field_name(field) {
            if !child.has_error() && child.start_byte() >= from && child.end_byte() <= to && child.end_byte() - child.start_byte() > 3 {
                let point = child.start_position().row as u32 + 1;
                return Some((point, point));
            }
        }
    }
    None
}
pub(super) fn refine(index: &Index, q: &str, hits: &mut [SearchHit]) {
    let probe = match std::env::var("REPOMAP_TUNE").as_deref() {
        Ok("lines=5") => 1,
        Ok("lines=6") => 2,
        Ok("lines=7") => 3,
        _ => 0,
    };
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
            if (i == 0 && probe < 2) || line.trim().is_empty() || line.trim_start().starts_with('#') || line.trim_start().starts_with("//")
            {
                continue;
            }
            let line_no = sym.start + i as u32;
            let named = positions.iter().any(|p| p.line == line_no && p.matches(&h.file));
            let low = line.to_ascii_lowercase();
            let matched = terms.iter().filter(|w| low.contains(w.as_str())).collect::<Vec<_>>();
            let strong = matched.iter().any(|w| w.contains('_') || w.len() >= 10);
            let code = probe == 3
                && matched.iter().any(|w| w.len() >= 5 && low.split(|c: char| !c.is_alphanumeric() && c != '_').any(|t| t == w.as_str()));
            if !code && !named && matched.len() < 2 && !strong {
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
        let parent = parsed
            .as_ref()
            .and_then(|t| t.root_node().named_descendant_for_byte_range(best.1, best.2))
            .and_then(|n| enclosing(n, sym.bytes.clone()));
        let span = if probe == 0 {
            parent
        } else {
            parent.filter(|(s, e)| s == e).or_else(|| {
                if probe >= 2 {
                    parsed.as_ref().and_then(|t| focus(t, src, best.1, best.2))
                } else {
                    None
                }
            })
        };
        if let Some(span) = span {
            (h.start, h.end) = span;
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
        std::fs::write(p, src.replace("check", "verify")).unwrap();
        assert_eq!(ask("Fix format_currency in render"), (1, 6, 1, 6));
    }
}
