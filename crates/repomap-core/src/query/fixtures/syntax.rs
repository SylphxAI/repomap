//! Read declarations, not references in strings or helper function bodies.
#![forbid(unsafe_code)]
use super::*;
use tree_sitter::Node;

fn children(n: Node<'_>) -> impl Iterator<Item = Node<'_>> {
    (0..n.named_child_count()).filter_map(move |i| n.named_child(i as u32)).filter(|n| !n.is_extra())
}

fn field<'a>(n: Node<'a>, name: &str) -> Option<Node<'a>> {
    n.child_by_field_name(name)
}
fn text<'a>(n: Node<'_>, src: &'a str) -> &'a str {
    src.get(n.byte_range()).unwrap_or_default()
}
fn literal<'a>(n: Node<'_>, src: &'a str) -> Option<&'a str> {
    if n.kind() != "string" {
        return None;
    }
    let value = text(n, src).trim_start_matches(['u', 'r', 'U', 'R']).trim_matches(['\'', '"']);
    (!value.contains(['\\', '{', '}'])).then_some(value)
}
fn names(n: Node<'_>, src: &str) -> Vec<String> {
    if let Some(s) = literal(n, src) {
        return s.split(',').map(|s| s.trim().to_owned()).collect();
    }
    children(n).filter_map(|n| literal(n, src).map(str::to_owned)).collect()
}
fn kw<'a>(args: Node<'a>, src: &str, name: &str) -> Option<Node<'a>> {
    children(args)
        .find_map(|arg| (arg.kind() == "keyword_argument" && text(field(arg, "name")?, src) == name).then(|| field(arg, "value"))?)
}

#[derive(Default)]
struct Decorators {
    fixture: bool,
    alias: Option<String>,
    auto: bool,
    requests: Requests,
    static_method: bool,
}

impl Decorators {
    fn add(&mut self, n: Node<'_>, src: &str, aliases: &HashMap<String, String>) {
        let callee = field(n, "function").unwrap_or(n);
        let name = text(callee, src).rsplit('.').next().unwrap_or_default();
        let name = aliases.get(name).map_or(name, String::as_str);
        let args = field(n, "arguments");
        match name {
            "fixture" | "yield_fixture" => {
                self.fixture = true;
                if let Some(a) = args {
                    self.auto = kw(a, src, "autouse").is_some_and(|v| text(v, src) == "True");
                    self.alias = kw(a, src, "name").and_then(|v| literal(v, src)).map(str::to_owned);
                }
            }
            "staticmethod" => self.static_method = true,
            "usefixtures" => {
                if let Some(a) = args {
                    self.requests.need.extend(children(a).filter_map(|v| literal(v, src).map(str::to_owned)));
                }
            }
            "parametrize" => {
                if let Some(a) = args {
                    let Some(v) = kw(a, src, "argnames").or_else(|| children(a).next()) else { return };
                    let indirect = kw(a, src, "indirect").or_else(|| children(a).nth(2).filter(|v| v.kind() != "keyword_argument"));
                    let all = indirect.is_some_and(|n| text(n, src) == "True");
                    let subset = indirect.map(|n| names(n, src)).unwrap_or_default();
                    for name in names(v, src) {
                        if all || subset.contains(&name) {
                            self.requests.need.push(name);
                        } else {
                            self.requests.direct.push(name);
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

fn parameters(args: Node<'_>, src: &str, method: bool) -> Vec<String> {
    let mut out = Vec::new();
    let mut receiver = method;
    let mut keyword = false;
    for arg in children(args) {
        let raw = text(arg, src);
        if raw == "/" {
            out.clear();
            continue;
        }
        if raw.starts_with('*') {
            keyword = true;
            continue;
        }
        let required = matches!(arg.kind(), "identifier" | "typed_parameter");
        if fixture_argument(required.into(), keyword.into(), receiver.into()) != 0 {
            out.push(raw.split(':').next().unwrap_or_default().trim().to_owned());
        }
        receiver = false;
    }
    out
}

pub(super) fn module(t: &Tree, src: &str) -> Scope {
    let mut aliases = HashMap::new();
    for node in children(t.root_node()).filter(|n| n.kind() == "import_from_statement") {
        for child in children(node).filter(|n| n.kind() == "aliased_import") {
            if let (Some(name), Some(alias)) = (field(child, "name"), field(child, "alias")) {
                aliases.insert(text(alias, src).into(), text(name, src).into());
            }
        }
    }
    scope_body(t.root_node(), src, &aliases, 0)
}

fn scope_body(root: Node<'_>, src: &str, aliases: &HashMap<String, String>, depth: usize) -> Scope {
    let mut scope = Scope::default();
    for node in children(root) {
        let mut d = Decorators::default();
        let def = if node.kind() == "decorated_definition" {
            for dec in children(node).filter(|n| n.kind() == "decorator") {
                if let Some(expr) = children(dec).next() {
                    d.add(expr, src, aliases);
                }
            }
            let Some(def) = field(node, "definition") else { continue };
            def
        } else {
            node
        };
        if def.kind() == "expression_statement" {
            let Some(a) = children(def).next().filter(|n| n.kind() == "assignment") else { continue };
            let (Some(left), Some(rhs)) = (field(a, "left"), field(a, "right")) else { continue };
            match text(left, src) {
                "pytestmark" => {
                    if rhs.kind() == "call" {
                        d.add(rhs, src, aliases);
                    } else {
                        for item in children(rhs) {
                            d.add(item, src, aliases);
                        }
                    }
                    scope.marks.extend(d.requests);
                }
                "__test__" if text(rhs, src) == "False" => scope.disabled = true,
                _ => {}
            }
            continue;
        }
        let Some(name) = field(def, "name").map(|n| text(n, src)) else { continue };
        if def.kind() == "class_definition" && depth < 32 {
            let unittest = field(def, "superclasses").is_some_and(|n| text(n, src).contains("TestCase"));
            if name.starts_with("Test") || unittest {
                if let Some(body) = field(def, "body") {
                    let mut class = scope_body(body, src, aliases, depth + 1);
                    class.marks.extend(d.requests);
                    scope.classes.push(class);
                }
            }
        } else if def.kind() == "function_definition" {
            if depth > 0 && matches!(name, "__init__" | "__new__") {
                scope.disabled = true;
            }
            if !d.fixture && !name.starts_with("test") {
                continue;
            }
            let Some(args) = field(def, "parameters") else { continue };
            let deps = parameters(args, src, depth != 0 && !d.static_method);
            if d.fixture {
                let name = d.alias.unwrap_or_else(|| name.into());
                if d.auto {
                    scope.marks.need.push(name.clone());
                }
                scope.defs.insert(name, Fixture { span: node.byte_range(), deps, changed: false });
            } else {
                d.requests.need.extend(deps);
                scope.tests.push(d.requests);
            }
        }
    }
    scope
}
