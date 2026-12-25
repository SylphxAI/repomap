//! Use the same conservative arity rules in linking and verification.
use tree_sitter::Node;
pub(crate) fn fixed_arity(args: Node, src: &str, definition: bool) -> Option<usize> {
    let mut n = 0;
    let mut cursor = args.walk();
    for child in args.named_children(&mut cursor).filter(|c| !c.is_extra()) {
        let value = src.get(child.byte_range())?;
        if matches!(child.kind(), "keyword_argument" | "spread_element" | "list_splat" | "dictionary_splat" | "variadic_argument")
            || definition && (value.contains(['=', '?', '*']) || value.contains("...") || child.kind().contains("separator"))
        {
            return None;
        }
        if definition && (child.kind() == "self_parameter" || (n == 0 && matches!(value, "self" | "cls"))) {
            continue;
        }
        if definition && child.kind() == "parameter_declaration" && value.contains(',') {
            return None;
        }
        n += 1;
    }
    Some(n)
}

pub(super) fn call(call_node: Node, byte: usize, src: &str) -> Option<usize> {
    let mut node = if call_node.named_child_count() == 0 && call_node.start_byte() <= byte && byte < call_node.end_byte() {
        call_node
    } else {
        call_node.named_descendant_for_byte_range(byte, byte + 1)?
    };
    for _ in 0..5 {
        node = node.parent()?;
        if let Some(args) = node.child_by_field_name("arguments") {
            if args.start_byte() <= byte {
                return None;
            }
            return fixed_arity(args, src, false);
        }
        if !matches!(
            node.kind(),
            "attribute"
                | "selector_expression"
                | "field_expression"
                | "scoped_identifier"
                | "member_expression"
                | "generic_function"
                | "optional_chain"
                | "qualified_identifier"
        ) {
            break;
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use crate::{BuildOptions, Index};
    #[test]
    fn overloaded_calls_select_compatible_targets() {
        for (name,source) in [
           ("Example.java","class Example { void draw(int a){} void draw(int a, int b){} void invoke(){draw(1,2);} }"),
           ("sample.go","package example\ntype A struct{}\ntype B struct{}\nfunc (v A) draw(a int){}\nfunc (v B) draw(a int, b int){}\nfunc invoke(x B){ x.draw(1,2) }"),
           ("sample.rs","struct A; struct B; impl A { fn draw(&self,a:i32){} } impl B { fn draw(&self,a:i32,b:i32){} } fn invoke(x:B){x.draw(1,2);}"),
           ("sample.py","class A:\n    def draw(self,a): pass\nclass B:\n    def draw(self,a,b): pass\ndef invoke(x): x.draw(1,2)\n"),
           ("sample.ts","class A { draw(a:number){} } class B { draw(a:number,b:number){} } function invoke(x:B){ x.draw(1,2); }"),
        ]{
            let temp=tempfile::tempdir().unwrap();
            std::fs::write(temp.path().join(name), source).unwrap();
            let idx=Index::build(temp.path(),&BuildOptions{use_cache:false,..Default::default()}).unwrap();
            let arities:Vec<_>=idx.sym_edges.iter().filter(|e|idx.symbols[e.from as usize].name=="invoke" && idx.symbols[e.to as usize].name=="draw").map(|e|idx.symbols[e.to as usize].arity).collect();
            assert_eq!(arities,[Some(2)],"{name} {:?}",idx.sym_edges);
        }
    }
}
