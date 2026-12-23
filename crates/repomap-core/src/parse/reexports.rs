//! ES module export names. Explicit declarations matter for `export *`, which
//! forwards only the public names of its source (and never the default).
use super::{bindings::Bindings, ExportFact};
use tree_sitter::Node;

fn token(node: Node, kind: &str) -> bool {
    let mut cursor = node.walk();
    let mut children = node.children(&mut cursor);
    children.any(|c| c.kind() == kind)
}

pub(super) fn collect(root: Node, src: &str, imports: &[String], bindings: &Bindings) -> Vec<ExportFact> {
    let text = |node: Node| src.get(node.byte_range()).unwrap_or("").trim_matches(['\'', '"']);
    let slot = |spec: &str| imports.binary_search_by(|s| s.as_str().cmp(spec)).ok().map(|i| i as u32);
    let mut exports = Vec::new();
    let mut add = |name: &str, original: &str, import| {
        if !name.is_empty() && name.len() <= 120 && !original.is_empty() && original.len() <= 120 {
            exports.push(ExportFact { name: name.into(), original: (original != name).then(|| original.into()), import });
        }
    };
    let mut cursor = root.walk();
    for stmt in root.named_children(&mut cursor).filter(|n| n.kind() == "export_statement") {
        if token(stmt, "type") {
            continue;
        }
        if let Some(decl) = stmt.child_by_field_name("declaration") {
            if let Some(id) = decl.child_by_field_name("name") {
                if matches!(
                    decl.kind(),
                    "function_declaration" | "generator_function_declaration" | "class_declaration" | "abstract_class_declaration"
                ) {
                    let name = text(id);
                    add(if token(stmt, "default") { "default" } else { name }, name, None);
                }
            } else if matches!(decl.kind(), "lexical_declaration" | "variable_declaration") {
                let mut vars = decl.walk();
                for var in decl.named_children(&mut vars) {
                    if let Some(id) = var.child_by_field_name("name").filter(|n| n.kind() == "identifier") {
                        add(text(id), text(id), None);
                    }
                }
            }
            continue;
        }
        let source = match stmt.child_by_field_name("source") {
            Some(n) => match slot(text(n)) {
                Some(i) => Some(i),
                None => continue,
            },
            None => None,
        };
        if source.is_some() && token(stmt, "*") {
            add("*", "*", source);
            continue;
        }
        let mut parts = stmt.walk();
        for clause in stmt.named_children(&mut parts).filter(|n| n.kind() == "export_clause") {
            let mut items = clause.walk();
            for item in clause.named_children(&mut items).filter(|n| n.kind() == "export_specifier" && !token(*n, "type")) {
                let Some(local) = item.child_by_field_name("name").map(text) else { continue };
                let alias = item.child_by_field_name("alias").map(text).unwrap_or(local);
                if source.is_none() {
                    if let Some((spec, original)) = bindings.named_import(local) {
                        if let Some(i) = slot(spec) {
                            add(alias, original, Some(i));
                        }
                        continue;
                    }
                }
                add(alias, local, source);
            }
        }
    }
    exports.sort_unstable_by(|a, b| a.name.cmp(&b.name));
    exports
}
