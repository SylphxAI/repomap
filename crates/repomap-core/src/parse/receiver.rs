//! Prefer a simple, explicitly annotated parameter type for a member call.
//! Never look through a closure or a previous use of the same variable.
use super::Lang;
use tree_sitter::Node;

fn simple(s: &str) -> bool {
    !s.is_empty() && s.len() <= 120 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

pub(super) fn annotation(lang: Lang, call_node: Node, byte: usize, name: &str, src: &str) -> Option<Box<str>> {
    if !matches!(lang, Lang::TypeScript | Lang::Tsx | Lang::Java | Lang::Rust | Lang::Go | Lang::Python)
        || !simple(name)
        || matches!(name, "self" | "this" | "cls" | "super" | "Self")
    {
        return None;
    }
    let mut current = if call_node.named_child_count() == 0 && call_node.start_byte() <= byte && byte < call_node.end_byte() {
        call_node
    } else {
        call_node.named_descendant_for_byte_range(byte, byte + 1)?
    };
    // Require direct access, not a selector on a temporary or nested value.
    let receiver = current.parent()?.named_child(0)?;
    if receiver.utf8_text(src.as_bytes()).ok()? != name {
        return None;
    }
    for _ in 0..24 {
        current = current.parent()?;
        if matches!(
            current.kind(),
            "lambda" | "closure_expression" | "arrow_function" | "lambda_expression" | "list_comprehension" | "generator_expression"
        ) {
            return None;
        }
        let Some(args) = current.child_by_field_name("parameters") else { continue };
        let body = current.child_by_field_name("body")?;
        if body.start_byte() > receiver.start_byte() || current.has_error() {
            return None;
        }
        let before = src.get(body.start_byte()..receiver.start_byte())?;
        if before.len() > 4096 || (before.contains(name) && before.split(|c: char| !c.is_alphanumeric() && c != '_').any(|s| s == name)) {
            return None;
        }
        let mut cursor = args.walk();
        for arg in args.named_children(&mut cursor) {
            let Some(key) = arg.child_by_field_name("pattern").or_else(|| arg.child_by_field_name("name")).or_else(|| arg.named_child(0))
            else {
                continue;
            };
            if key.utf8_text(src.as_bytes()).ok()? != name {
                continue;
            }
            let annotation = arg.child_by_field_name("type")?.utf8_text(src.as_bytes()).ok()?.trim();
            let ty = match lang {
                Lang::TypeScript | Lang::Tsx => annotation.strip_prefix(':')?.trim(),
                Lang::Go => annotation.strip_prefix('*').unwrap_or(annotation),
                Lang::Rust => annotation.strip_prefix('&').unwrap_or(annotation).trim().trim_start_matches("mut "),
                Lang::Python if annotation.starts_with(['\'', '"']) => {
                    let quote = annotation.chars().next()?;
                    annotation.strip_prefix(quote)?.strip_suffix(quote)?
                }
                _ => annotation,
            };
            return simple(ty).then(|| ty.into());
        }
        return None;
    }
    None
}

#[cfg(test)]
mod tests {
    use crate::{BuildOptions, Index};
    #[test]
    fn ambiguous_or_shadowed_parameters_do_not_supply_owner_evidence() {
        use super::Lang;
        for source in [
            "def f(item: Left | Right): item.draw()",
            "def f(item: Left):\n    item = Right()\n    item.draw()",
            "def f(item: Left): return lambda item: item.draw()",
            "def f(item: Left): return holder.item.draw()",
            "def f(item): return item.draw()",
        ] {
            let mut parser = tree_sitter::Parser::new();
            parser.set_language(&Lang::Python.grammar()).unwrap();
            let tree = parser.parse(source, None).unwrap();
            assert!(!tree.root_node().has_error());
            assert_eq!(
                super::annotation(
                    Lang::Python,
                    tree.root_node()
                        .named_descendant_for_byte_range(source.find("draw").unwrap(), source.find("draw").unwrap() + 1)
                        .unwrap(),
                    source.find("draw").unwrap(),
                    "item",
                    source
                ),
                None,
                "{source}"
            );
        }
    }

    #[test]
    fn equally_shaped_methods_follow_parameter_annotations() {
        let mut errors = Vec::new();
        for (file, text) in [
           ("Example.java","class Left { void draw(int n){} } class Right { void draw(int n){} } class App { void invoke(Right brush){brush.draw(1);} }"),
           ("sample.go","package example\ntype Left struct{}\ntype Right struct{}\nfunc (v Left) draw(a int){}\nfunc (v Right) draw(a int){}\nfunc invoke(brush *Right){ brush.draw(1) }"),
           ("sample.rs","struct Left; struct Right; impl Left { fn draw(&self,n:i32){} } impl Right { fn draw(&self,n:i32){} } fn invoke(brush:&Right){brush.draw(1);}"),
           ("sample.py","class Left:\n    def draw(self,a): pass\nclass Right:\n    def draw(self,a): pass\ndef invoke(brush: Right): brush.draw(1)\n"),
           ("sample.ts","class Left { draw(a:number){} } class Right { draw(a:number){} } function invoke(brush:Right){ brush.draw(1); }"),
        ]{
            let temp=tempfile::tempdir().unwrap();
            std::fs::write(temp.path().join(file), text).unwrap();
            let idx=Index::build(temp.path(),&BuildOptions{use_cache:false,..Default::default()}).unwrap();
            let owners:Vec<_>=idx.sym_edges.iter().filter(|e|idx.symbols[e.from as usize].name=="invoke" && idx.symbols[e.to as usize].name=="draw").map(|e|idx.symbols[e.to as usize].owner.clone()).collect();
            if owners!=[Some("Right".into())] {errors.push((file,owners));}
        }
        assert!(errors.is_empty(), "{errors:?}");
    }
}
