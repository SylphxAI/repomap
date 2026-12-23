//! A line directory built from the same syntax tree as the symbol table.
//! Zero is no site. The low seven bits record an inclusive length. The
//! high bit distinguishes a predicate or a field value from an operation.
use serde::{Deserialize, Serialize};
use tree_sitter::Node;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub(crate) struct Sites(Box<[u8]>);
impl Sites {
    pub(crate) fn span(&self, line: u32) -> Option<(u32, bool)> {
        let value = *self.0.get(line.checked_sub(1)? as usize)?;
        let width = value & 127;
        (width > 0).then(|| (line + u32::from(width) - 1, value >= 128))
    }
}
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

fn record(rows: &mut [u8], node: Node, part: bool) {
    if node.has_error() || node.is_missing() {
        return;
    }
    let start = node.start_position().row;
    let end = node.end_position();
    let n = (end.row + usize::from(end.column != 0)).saturating_sub(start);
    if !(1..=127).contains(&n) {
        return;
    }
    if let Some(slot) = rows.get_mut(start) {
        // Prefer an entire operation over its nested calls.
        if *slot == 0 {
            *slot = n as u8 | if part { 128 } else { 0 };
        }
    }
}

pub(super) fn collect(root: Node, lines: usize) -> Sites {
    let mut rows = vec![0; lines];
    let mut cursor = root.walk();
    loop {
        let n = cursor.node();
        let mut descend = n.is_named() && n.child_count() > 0;
        if descend {
            let k = n.kind();
            if statement(k) {
                record(&mut rows, n, false);
                if n.start_position().row == n.end_position().row {
                    descend = false;
                }
            } else if matches!(
                k,
                "if_statement" | "if_expression" | "elif_clause" | "while_statement" | "conditional_expression" | "for_statement"
            ) {
                if let Some(condition) = n.child_by_field_name("condition") {
                    record(&mut rows, condition, true);
                }
            } else if matches!(
                k,
                "field_initializer"
                    | "keyword_argument"
                    | "keyed_element"
                    | "enum_variant"
                    | "object_assignment_pattern"
                    | "method_signature"
                    | "field_definition"
                    | "type_spec"
            ) {
                record(&mut rows, n, true);
            }
        }
        if descend && cursor.goto_first_child() {
            continue;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                return Sites(rows.into_boxed_slice());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{lang::Lang, parse::extract};
    #[test]
    fn identify_operations_without_reparsing() {
        let f =
            extract("a.py", Some(Lang::Python), "def f(x):\n    if x < 0:\n        return call(\n            x)\n    raise ValueError()\n");
        assert_eq!(f.sites.span(0), None);
        assert_eq!(f.sites.span(1), None);
        assert_eq!(f.sites.span(2), Some((2, true)));
        assert_eq!(f.sites.span(3), Some((4, false)));
        assert_eq!(f.sites.span(5), Some((5, false)));
        assert_eq!(f.sites.span(6), None);
    }
}
