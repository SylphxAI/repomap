//! Oracle-only Go selector evidence. A path starts with a named type or a
//! declared function result. The linker resolves each field/result in the
//! package, never by a method's spelling alone.
use super::FileFacts;
use std::collections::HashMap;
use tree_sitter::Node;

fn text<'a>(n: Node, src: &'a str) -> &'a str {
    &src[n.byte_range()]
}

fn named(n: Node, src: &str) -> Option<String> {
    let mut ty = n;
    let mut prefix = String::new();
    for _ in 0..8 {
        ty = match ty.kind() {
            "pointer_type" | "parenthesized_type" => ty.named_child(0)?,
            "slice_type" | "array_type" => {
                prefix.push_str("[]");
                ty.child_by_field_name("element")?
            }
            "generic_type" => ty.child_by_field_name("type")?,
            "type_identifier" | "identifier" => return Some(format!("{prefix}{}", text(ty, src))),
            _ => return None,
        };
    }
    None
}

// The oracle omits display signatures. Retain only the named first result
// or named struct fields needed for cross-file selectors in that slot.
fn signature(n: Node, src: &str) -> Option<String> {
    if n.kind() == "type_spec" {
        let ty = n.child_by_field_name("type")?;
        if matches!(ty.kind(), "slice_type" | "array_type") {
            return named(ty, src);
        }
        if ty.kind() != "struct_type" {
            return None;
        }
        let list = ty.named_child(0)?;
        let mut fields = String::new();
        for f in list.named_children(&mut list.walk()) {
            let Some(t) = f.child_by_field_name("type").and_then(|t| named(t, src)) else { continue };
            for id in f.children_by_field_name("name", &mut f.walk()) {
                fields.push_str(text(id, src));
                fields.push(':');
                fields.push_str(&t);
                fields.push(' ');
            }
        }
        return Some(fields);
    }
    let mut result = n.child_by_field_name("result")?;
    if result.kind() == "parameter_list" {
        result = result.named_child(0)?.child_by_field_name("type")?;
    }
    named(result, src)
}

#[derive(Default)]
struct Locals<'a> {
    values: HashMap<&'a str, Vec<Option<String>>>,
    stack: Vec<(&'a str, usize)>,
}
impl<'a> Locals<'a> {
    fn bind(&mut self, name: &'a str, ty: Option<String>, end: usize) {
        self.stack.push((name, end));
        self.values.entry(name).or_default().push(ty.filter(|s| s.len() <= 512));
    }
    fn expr(&self, n: Node, src: &str, depth: u8) -> Option<String> {
        let inner = |v| self.expr(v, src, depth.checked_sub(1)?);
        match n.kind() {
            "identifier" => {
                let key = text(n, src);
                match self.values.get(key).and_then(|v| v.last()) {
                    Some(v) => v.clone(),
                    None => Some(key.into()), // method expression T.M
                }
            }
            "parenthesized_expression" | "unary_expression" => inner(n.named_child(0)?),
            "index_expression" => Some(format!("{}.[]", inner(n.child_by_field_name("operand")?)?)),
            "type_assertion_expression" | "type_conversion_expression" | "composite_literal" => named(n.child_by_field_name("type")?, src),
            "selector_expression" => {
                Some(format!("{}.{}", inner(n.child_by_field_name("operand")?)?, text(n.child_by_field_name("field")?, src)))
            }
            "func_literal" => signature(n, src).map(|result| format!("func:{result}")),
            "call_expression" => {
                let f = n.child_by_field_name("function")?;
                if f.kind() == "identifier" {
                    if let Some(local) = self.values.get(text(f, src)).and_then(|v| v.last()) {
                        return local.as_deref()?.strip_prefix("func:").map(String::from);
                    }
                    if text(f, src) == "new" {
                        return named(n.child_by_field_name("arguments")?.named_child(0)?, src);
                    }
                    Some(format!("{}()", text(f, src)))
                } else if f.kind() == "selector_expression" {
                    Some(format!("{}()", inner(f)?))
                } else {
                    None
                }
            }
            _ => None,
        }
    }
    fn declare(&mut self, n: Node, src: &'a str, end: usize) {
        let ty = n.child_by_field_name("type");
        let left = n.child_by_field_name("left");
        let right = n.child_by_field_name("right").or_else(|| n.child_by_field_name("value"));
        let mut c = n.walk();
        let names: Vec<_> = if let Some(l) = left {
            l.named_children(&mut c).filter(|x| !x.is_extra()).collect()
        } else {
            n.children_by_field_name("name", &mut c).collect()
        };
        let mut pending = Vec::new();
        for (i, id) in names.into_iter().enumerate() {
            if id.kind() != "identifier" {
                continue;
            }
            let t = if let Some(t) = ty {
                named(t, src)
            } else if n.kind() == "range_clause" {
                right.filter(|_| i == 1).and_then(|v| self.expr(v, src, 8)).map(|t| format!("{t}.[]"))
            } else {
                right.and_then(|r| r.named_child(i as u32)).and_then(|v| self.expr(v, src, 8))
            };
            pending.push((text(id, src), t));
        }
        for (name, t) in pending {
            self.bind(name, t, end);
        }
    }
}

pub(super) fn refine(root: Node, src: &str, facts: &mut FileFacts) {
    for sym in &mut facts.symbols {
        if let Some(n) = root.named_descendant_for_byte_range(sym.bytes.start, sym.bytes.end) {
            sym.signature = signature(n, src).unwrap_or_default();
        }
    }
    // Query matches arrive when the method name is reached, including
    // nested selectors. Check the name and line before attaching evidence.
    let mut calls = facts.calls.iter_mut().filter(|c| c.member);
    let mut scopes = vec![root.end_byte()];
    let mut locals = Locals::default();
    let mut cursor = root.walk();
    loop {
        let n = cursor.node();
        match n.kind() {
            "function_declaration"
            | "method_declaration"
            | "func_literal"
            | "block"
            | "for_statement"
            | "if_statement"
            | "expression_switch_statement"
            | "type_switch_statement"
            | "type_case"
            | "expression_case"
            | "communication_case"
            | "default_case" => {
                scopes.push(n.end_byte());
                if matches!(n.kind(), "type_case" | "default_case") {
                    if let Some(alias) = n.parent().and_then(|p| p.child_by_field_name("alias")) {
                        let t = n.child_by_field_name("type").filter(|_| n.children_by_field_name("type", &mut n.walk()).count() == 1);
                        locals.bind(text(alias, src), t.and_then(|v| named(v, src)), n.end_byte());
                    }
                }
            }
            "field_identifier" if n.end_byte() - n.start_byte() <= 120 => {
                if let Some(sel) = n
                    .parent()
                    .filter(|s| s.kind() == "selector_expression" && s.parent().and_then(|p| p.child_by_field_name("function")) == Some(*s))
                {
                    if let Some(c) = calls.next().filter(|c| c.name == text(n, src) && c.line as usize == n.start_position().row + 1) {
                        c.receiver_type =
                            sel.child_by_field_name("operand").and_then(|v| locals.expr(v, src, 8)).map(String::into_boxed_str);
                    }
                }
            }
            _ => {}
        }
        if n.is_named() && cursor.goto_first_child() {
            continue;
        }
        loop {
            let n = cursor.node();
            match n.kind() {
                "var_spec" | "short_var_declaration" | "range_clause" => locals.declare(n, src, *scopes.last().unwrap()),
                "parameter_declaration" | "variadic_parameter_declaration"
                    if n.parent()
                        .and_then(|p| p.parent())
                        .is_some_and(|p| matches!(p.kind(), "function_declaration" | "method_declaration" | "func_literal")) =>
                {
                    locals.declare(n, src, *scopes.last().unwrap())
                }
                _ => {}
            }
            while scopes.len() > 1 && scopes.last() == Some(&n.end_byte()) {
                scopes.pop();
                while locals.stack.last().is_some_and(|&(_, end)| end == n.end_byte()) {
                    let (key, _) = locals.stack.pop().unwrap();
                    locals.values.get_mut(key).unwrap().pop();
                }
            }
            if cursor.goto_next_sibling() {
                break;
            }
            if !cursor.goto_parent() {
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::graph::oracle::Oracle;

    #[test]
    fn methods_require_receiver_evidence_across_package_files() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("types.go"),
            r#"package p
type A struct{}
type B struct{}
func (a *A) Ping() {}
func (b B) Ping() {}
func (a *A) Only() {}
type I interface { Only() }
type Holder struct { Good *A; Other I }
func Make() *A { return &A{} }
func Dynamic() I { return Make() }
"#,
        )
        .unwrap();
        std::fs::write(
            dir.path().join("use.go"),
            r#"package p
func (a *A) Self() { a.Ping(); a.Ping() }
func Use(h Holder, b B) { h.Good.Ping(); b.Ping() }
func Local() { var x *A; x.Ping(); { x := B{}; x.Ping() }; x.Only() }
func Factory() { a := Make(); a.Ping(); Make().Only() }
func Unknown(h Holder, x I) { x.Only(); h.Other.Only(); Dynamic().Only() }
func Shadow(x *A) { if x := Dynamic(); x != nil { x.Only() } }
"#,
        )
        .unwrap();
        let graph = Oracle::build(dir.path()).unwrap();
        assert_eq!(
            graph.query("types.go:4#Ping").unwrap().callers,
            ["use.go:2#Self", "use.go:3#Use", "use.go:4#Local", "use.go:5#Factory"]
        );
        assert_eq!(graph.query("types.go:5#Ping").unwrap().callers, ["use.go:3#Use", "use.go:4#Local"]);
        assert_eq!(graph.query("types.go:6#Only").unwrap().callers, ["use.go:4#Local", "use.go:5#Factory"]);
    }
}
