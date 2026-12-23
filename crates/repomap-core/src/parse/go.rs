//! Extract comparable, unqualified Go method sets. Unsupported signatures,
//! embedded interfaces and methods on generic receivers provide no proof.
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

fn params(n: Node, src: &str) -> Option<String> {
    if n.kind() != "parameter_list" {
        return simple(n, src);
    }
    let mut types = Vec::new();
    let mut c = n.walk();
    for child in n.named_children(&mut c).filter(|x| !x.is_extra()) {
        if child.kind() != "parameter_declaration" {
            return None;
        }
        let ty = simple(child.child_by_field_name("type")?, src)?;
        let count = child.children_by_field_name("name", &mut child.walk()).count().max(1);
        types.extend(std::iter::repeat_n(ty, count));
    }
    Some(types.join(","))
}

fn signature(n: Node, src: &str) -> Option<(String, String)> {
    let name = text(n.child_by_field_name("name")?, src)?;
    let args = params(n.child_by_field_name("parameters")?, src)?;
    let results = match n.child_by_field_name("result") {
        Some(r) => params(r, src)?,
        None => String::new(),
    };
    Some((name.into(), format!("({args})({results})")))
}

fn collect_method(n: Node, src: &str) -> Option<(String, String, String)> {
    let p = n.child_by_field_name("receiver")?.named_child(0)?;
    let mut ty = p.child_by_field_name("type")?;
    if ty.kind() == "pointer_type" {
        ty = ty.named_child(0)?;
    }
    let owner = simple(ty, src)?;
    let (name, sig) = signature(n, src)?;
    Some((owner, name, sig))
}

pub(super) fn collect(root: Node, src: &str) -> Option<Box<Methods>> {
    if root.has_error() {
        return None;
    }
    let mut m = Methods::default();
    let mut c = root.walk();
    for item in root.named_children(&mut c) {
        match item.kind() {
            "package_clause" => m.package = text(item.named_child(0)?, src)?.into(),
            "method_declaration" => {
                if let Some(method) = collect_method(item, src) {
                    m.methods.push(method)
                }
            }
            "type_declaration" => {
                let mut cursor = item.walk();
                for decl in item.named_children(&mut cursor).filter(|n| n.kind() == "type_spec") {
                    let ty = decl.child_by_field_name("type")?;
                    if ty.kind() != "interface_type" {
                        continue;
                    }
                    let mut it = ty.walk();
                    let req: Option<Vec<_>> = ty.named_children(&mut it).filter(|x| !x.is_extra()).map(|n| signature(n, src)).collect();
                    if let Some(req) = req.filter(|r| !r.is_empty()) {
                        m.requirements.push((text(decl.child_by_field_name("name")?, src)?.into(), req));
                    }
                }
            }
            _ => {}
        }
    }
    (!m.package.is_empty() && !(m.methods.is_empty() && m.requirements.is_empty())).then(|| Box::new(m))
}
