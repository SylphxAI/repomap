//! The ordinary index only trusts explicit, unqualified signatures. The
//! oracle also links package-local type declarations and promoted methods.
use super::*;
use tree_sitter::Node;

#[derive(Serialize, Deserialize, Debug, Clone, Default)]
pub(crate) struct Methods {
    pub package: String,
    pub requirements: Vec<(String, Vec<(String, String)>)>,
    pub methods: Vec<(String, String, String)>,
}

fn text<'a>(n: Node, src: &'a str) -> Option<&'a str> {
    src.get(n.byte_range())
}

fn simple(n: Node, src: &str) -> Option<String> {
    if n.kind() != "type_identifier" {
        return None;
    }
    let val = text(n, src)?;
    Some(
        match val {
            "byte" => "uint8",
            "rune" => "int32",
            _ => val,
        }
        .to_owned(),
    )
}

// Canonicalize tokens, not the source slice: comments and whitespace don't
// distinguish types, but e.g. *p.T, []p.T and chan T must remain distinct.
fn type_expr(n: Node, src: &str, depth: usize) -> Option<String> {
    if depth > 64 {
        return None;
    }
    let mut cursor = n.walk();
    let mut children = n.children(&mut cursor).filter(|x| !x.is_extra());
    match n.kind() {
        "type_identifier" => simple(n, src),
        "parenthesized_type" => type_expr(children.find(|x| x.is_named())?, src, depth + 1),
        "function_type" => Some(format!("func{}", shape::<true>(n, src, depth + 1)?)),
        "interface_type" if !n.named_children(&mut n.walk()).any(|x| !x.is_extra()) => Some("any".into()),
        "qualified_type" => {
            Some(format!("{}.{}", text(n.child_by_field_name("package")?, src)?, text(n.child_by_field_name("name")?, src)?))
        }
        _ if n.child_count() == 0 => Some(text(n, src)?.into()),
        _ => Some(children.map(|child| type_expr(child, src, depth + 1)).collect::<Option<Vec<_>>>()?.join(" ")),
    }
}

fn params<const ORACLE: bool>(n: Node, src: &str, depth: usize) -> Option<String> {
    let ty = |node| if ORACLE { type_expr(node, src, depth) } else { simple(node, src) };
    if n.kind() != "parameter_list" {
        return ty(n);
    }
    let mut types = Vec::new();
    let mut c = n.walk();
    for child in n.named_children(&mut c).filter(|x| !x.is_extra()) {
        let variadic = ORACLE && child.kind() == "variadic_parameter_declaration";
        if !variadic && child.kind() != "parameter_declaration" {
            return None;
        }
        let mut t = ty(child.child_by_field_name("type")?)?;
        if variadic {
            t.insert_str(0, "...");
        }
        let count = child.children_by_field_name("name", &mut child.walk()).count().max(1);
        types.extend(std::iter::repeat_n(t, count));
    }
    Some(types.join(","))
}

fn shape<const ORACLE: bool>(n: Node, src: &str, depth: usize) -> Option<String> {
    let args = params::<ORACLE>(n.child_by_field_name("parameters")?, src, depth)?;
    let results = match n.child_by_field_name("result") {
        Some(r) => params::<ORACLE>(r, src, depth)?,
        None => String::new(),
    };
    Some(format!("({args})({results})"))
}

fn signature<const ORACLE: bool>(n: Node, src: &str) -> Option<(String, String)> {
    if ORACLE && n.kind() == "type_elem" {
        // Real signatures always have parentheses. An empty signature marks
        // an embedded interface whose definition may live in another file.
        let mut c = n.walk();
        let mut terms = n.named_children(&mut c).filter(|x| !x.is_extra());
        let base = terms.next()?;
        if terms.next().is_some() || !matches!(base.kind(), "type_identifier" | "qualified_type") {
            return None;
        }
        return Some((type_expr(base, src, 0)?, String::new()));
    }
    let name = text(n.child_by_field_name("name")?, src)?;
    Some((name.into(), shape::<ORACLE>(n, src, 0)?))
}

fn collect_method<const ORACLE: bool>(n: Node, src: &str) -> Option<(String, String, String)> {
    let p = n.child_by_field_name("receiver")?.named_child(0)?;
    let mut ty = p.child_by_field_name("type")?;
    if ty.kind() == "pointer_type" {
        ty = ty.named_child(0)?;
    }
    if ORACLE && ty.kind() == "generic_type" {
        ty = ty.child_by_field_name("type")?;
    }
    let owner = simple(ty, src)?;
    let (name, sig) = signature::<ORACLE>(n, src)?;
    Some((owner, name, sig))
}

// Only the oracle records struct selectors in requirements, keyed by their
// struct definition. A named field blocks promotion; an unnamed T or *T
// additionally contributes T's methods to the method set of *S.
fn fields(ty: Node, src: &str) -> Option<Vec<(String, String)>> {
    let mut out = Vec::new();
    let list = ty.named_children(&mut ty.walk()).find(|n| n.kind() == "field_declaration_list")?;
    for f in list.named_children(&mut list.walk()).filter(|n| n.kind() == "field_declaration") {
        if f.child_by_field_name("name").is_some() {
            for name in f.children_by_field_name("name", &mut f.walk()) {
                out.push((text(name, src)?.into(), String::new()));
            }
        } else {
            let mut base = f.child_by_field_name("type")?;
            if base.kind() == "generic_type" {
                base = base.child_by_field_name("type")?;
            }
            let name = text(base.child_by_field_name("name").unwrap_or(base), src)?;
            out.push((name.into(), if base.kind() == "type_identifier" { name.into() } else { String::new() }));
        }
    }
    Some(out)
}

pub(super) fn collect(root: Node, src: &str) -> Option<Box<Methods>> {
    extract::<false>(root, src)
}

pub(super) fn oracle(root: Node, src: &str) -> Option<Box<Methods>> {
    extract::<true>(root, src)
}

fn extract<const ORACLE: bool>(root: Node, src: &str) -> Option<Box<Methods>> {
    if root.has_error() {
        return None;
    }
    let mut m = Methods::default();
    let mut c = root.walk();
    for item in root.named_children(&mut c) {
        match item.kind() {
            "package_clause" => m.package = text(item.named_child(0)?, src)?.into(),
            "method_declaration" => {
                if let Some(method) = collect_method::<ORACLE>(item, src) {
                    m.methods.push(method)
                }
            }
            "type_declaration" => {
                let mut cursor = item.walk();
                for decl in item.named_children(&mut cursor).filter(|n| n.kind() == "type_spec") {
                    let ty = decl.child_by_field_name("type")?;
                    let req = match ty.kind() {
                        "interface_type" => {
                            ty.named_children(&mut ty.walk()).filter(|x| !x.is_extra()).map(|n| signature::<ORACLE>(n, src)).collect()
                        }
                        "struct_type" if ORACLE => fields(ty, src),
                        "type_identifier" if ORACLE && text(ty, src)? == "any" => Some(Vec::new()),
                        _ => continue,
                    };
                    if let Some(req) = req.filter(|r| ORACLE || !r.is_empty()) {
                        m.requirements.push((text(decl.child_by_field_name("name")?, src)?.into(), req));
                    }
                }
            }
            _ => {}
        }
    }
    (!m.package.is_empty() && (ORACLE || !m.methods.is_empty() || !m.requirements.is_empty())).then(|| Box::new(m))
}

#[test]
fn oracle_types_do_not_change_index_signatures() {
    let mut parser = Parser::new();
    parser.set_language(&Lang::Go.grammar()).unwrap();
    let src = r#"package p
type Plain interface { Write(a,b byte) rune }
type Codec interface { Convert(func([]uint8) any) <-chan *pkg.Value }
func (C) Convert(fn func(data []byte) (x interface{})) <-chan *pkg.Value { return nil }
"#;
    let tree = parser.parse(src, None).unwrap();
    let indexed = collect(tree.root_node(), src).unwrap();
    let graph = oracle(tree.root_node(), src).unwrap();
    assert!(indexed.methods.is_empty());
    assert_eq!(indexed.requirements, [("Plain".into(), vec![("Write".into(), "(uint8,uint8)(int32)".into())])]);
    assert_eq!(graph.requirements[0], indexed.requirements[0]);
    assert_eq!(graph.requirements[1].1[0].1, graph.methods[0].2);
}
