//! Source-local lexical evidence. All names borrow the parse input until we
//! freeze just the calls that have a binding, using slots in sorted imports.
use super::{CallBinding, Lang};
use std::collections::HashMap;
use tree_sitter::Node;

#[derive(Clone, Copy)]
enum Target<'a> {
    Module(&'a str),
    Import(&'a str, &'a str),
    From(&'a str, &'a str),
    Value(&'a str, Option<&'a str>, usize),
    Parameter,
    Selector(&'a str, &'a str),
}

struct Scope<'a> {
    start: usize,
    end: usize,
    target: Target<'a>,
}

#[derive(Default)]
pub(super) struct Bindings<'a> {
    modules: std::collections::HashSet<&'a str>,
    names: HashMap<&'a str, Vec<Scope<'a>>>,
}

fn text<'a>(node: Node, src: &'a str) -> &'a str {
    src.get(node.byte_range()).unwrap_or("")
}

fn field<'a>(node: Node, name: &str, src: &'a str) -> Option<&'a str> {
    node.child_by_field_name(name).map(|n| text(n, src))
}

impl<'a> Bindings<'a> {
    pub(super) fn rust_modules(&mut self, root: Node, src: &'a str) {
        let mut cursor = root.walk();
        self.modules.extend(
            root.named_children(&mut cursor)
                .filter(|n| n.kind() == "mod_item" && n.child_by_field_name("body").is_none())
                .filter_map(|n| field(n, "name", src)),
        );
    }

    fn insert(&mut self, key: &'a str, start: usize, end: usize, target: Target<'a>) {
        if !key.is_empty() && key.len() <= 120 {
            self.names.entry(key).or_default().push(Scope { start, end, target });
        }
    }

    fn lookup(&self, name: &str, byte: usize) -> Option<Target<'a>> {
        let bindings = self.names.get(name)?;
        let mut hits = bindings.iter().filter(|s| s.start <= byte && byte < s.end);
        let mut best = hits.next()?;
        let mut ambiguous = false;
        for s in hits {
            if s.end - s.start < best.end - best.start {
                best = s;
                ambiguous = false;
            } else if s.start == best.start && s.end == best.end {
                ambiguous = true;
            }
        }
        (!ambiguous).then_some(best.target)
    }

    pub(super) fn named_import(&self, local: &str) -> Option<(&'a str, &'a str)> {
        match self.lookup(local, 0)? {
            Target::Import(spec, name) => Some((spec, name)),
            _ => None,
        }
    }

    pub(super) fn forwards(&self, imports: &[String]) -> Vec<super::ExportFact> {
        let mut rows = Vec::new();
        for &local in self.names.keys() {
            let Some(Target::From(spec, name) | Target::Import(spec, name)) = self.lookup(local, 0) else { continue };
            let Ok(i) = imports.binary_search_by(|s| s.as_str().cmp(spec)) else { continue };
            rows.push(super::ExportFact { name: local.into(), original: (name != local).then(|| name.into()), import: Some(i as u32) });
        }
        rows.sort_by(|a, b| a.name.cmp(&b.name));
        rows
    }

    pub(super) fn import(&mut self, lang: Lang, source: Node, src: &'a str) {
        let spec = text(source, src).trim_matches(['\'', '"', '`']);
        let Some(parent) = source.parent() else { return };
        match lang {
            Lang::TypeScript | Lang::Tsx | Lang::JavaScript => {
                let Some(stmt) = parent.parent().filter(|n| n.kind() == "import_statement") else { return };
                let Some(clause) = stmt.named_child(0).filter(|n| n.kind() == "import_clause") else { return };
                let mut cursor = clause.walk();
                for node in clause.named_children(&mut cursor) {
                    let mut child = node.walk();
                    for item in node.named_children(&mut child) {
                        if node.kind() == "namespace_import" && item.kind() == "identifier" {
                            self.insert(text(item, src), 0, src.len(), Target::Module(spec));
                        } else if item.kind() == "import_specifier" {
                            let Some(name) = field(item, "name", src) else { continue };
                            let local = field(item, "alias", src).unwrap_or(name);
                            self.insert(local, 0, src.len(), Target::Import(spec, name));
                        }
                    }
                }
            }
            Lang::Python => {
                // Do not leak local or conditional imports into module scope.
                let stmt = if parent.kind() == "aliased_import" { parent.parent() } else { Some(parent) };
                let Some(stmt) = stmt else { return };
                let Some(body) = stmt.parent() else { return };
                let mut bind = |key, target| match body.kind() {
                    "module" => self.insert(key, 0, src.len(), target),
                    "block" if body.parent().is_some_and(|n| n.kind() == "function_definition") => {
                        self.python_bind(key, body, stmt, target);
                    }
                    _ => {}
                };
                if stmt.kind() == "import_from_statement" {
                    let mut cursor = stmt.walk();
                    for node in stmt.children_by_field_name("name", &mut cursor) {
                        let name = field(node, "name", src).unwrap_or_else(|| text(node, src));
                        let local = field(node, "alias", src).unwrap_or(name);
                        bind(local, Target::From(spec, name));
                    }
                } else if stmt.kind() == "import_statement" {
                    let alias = if parent.kind() == "aliased_import" { field(parent, "alias", src) } else { None };
                    bind(alias.unwrap_or(spec), Target::Module(spec));
                }
            }
            Lang::Rust if parent.kind() == "use_declaration" && parent.parent().is_some_and(|n| n.kind() == "source_file") => {
                if spec.contains(['{', '*']) {
                    return;
                }
                let (path, alias) = spec.split_once(" as ").map_or((spec, None), |(p, a)| (p, Some(a.trim())));
                let Some((prefix, name)) = path.rsplit_once("::") else { return };
                let first = prefix.split("::").next().unwrap_or_default();
                if self.modules.contains(first) || matches!(first, "crate" | "super" | "self") {
                    self.insert(alias.unwrap_or(name), 0, src.len(), Target::Import(spec, name));
                }
            }
            Lang::Go => {
                let alias = field(parent, "name", src).unwrap_or_else(|| spec.rsplit('/').next().unwrap_or(spec));
                if !matches!(alias, "." | "_") {
                    self.insert(alias, 0, src.len(), Target::Module(spec));
                }
            }
            _ => {}
        }
    }

    /// Function parameters are lexical bindings, including callback arguments.
    /// A caller-supplied callback must not link to an unrelated global definition.
    pub(super) fn function(&mut self, lang: Lang, node: Node, src: &'a str) {
        if !matches!(lang, Lang::Go | Lang::Python | Lang::TypeScript | Lang::JavaScript | Lang::Tsx) {
            return;
        }
        let func = node.child_by_field_name("value").unwrap_or(node);
        let Some(body) = func.child_by_field_name("body") else { return };
        let mut block = |key| self.insert(key, body.start_byte(), body.end_byte(), Target::Parameter);
        if let Some(name) = field(func, "parameter", src) {
            block(name);
        }
        if let Some(args) = func.child_by_field_name("parameters") {
            let mut cursor = args.walk();
            for arg in args.named_children(&mut cursor) {
                if lang == Lang::Go {
                    let mut c = arg.walk();
                    for id in arg.children_by_field_name("name", &mut c) {
                        block(text(id, src));
                    }
                } else {
                    let name = match arg.kind() {
                        "identifier" => Some(arg),
                        "typed_parameter" => arg.named_child(0),
                        "assignment_pattern" => arg.child_by_field_name("left"),
                        _ => arg.child_by_field_name("pattern").or_else(|| arg.child_by_field_name("name")),
                    };
                    if let Some(id) = name.filter(|id| id.kind() == "identifier") {
                        block(text(id, src));
                    }
                }
            }
        }
        if lang == Lang::Go {
            self.go_locals(body, src);
        } else if lang == Lang::Python {
            self.python_locals(body, src);
        }
    }

    // A local name is unbound before its first write. The smallest enclosing
    // range in lookup() then picks the latest assignment before the call.
    fn python_bind(&mut self, key: &'a str, body: Node, stmt: Node, target: Target<'a>) {
        let start = body.start_byte();
        let end = body.end_byte();
        if !self.names.get(key).is_some_and(|scopes| scopes.iter().rev().any(|s| s.start == start && s.end == end)) {
            self.insert(key, start, end, Target::Parameter);
        }
        self.insert(key, stmt.end_byte(), end, target);
    }

    fn python_locals(&mut self, body: Node, src: &'a str) {
        let mut cursor = body.walk();
        for stmt in body.named_children(&mut cursor) {
            if stmt.kind() != "expression_statement" {
                continue;
            }
            let Some(assign) = stmt.named_child(0).filter(|n| n.kind() == "assignment") else { continue };
            let Some(left) = assign.child_by_field_name("left").filter(|n| n.kind() == "identifier") else { continue };
            let Some(rhs) = assign.child_by_field_name("right") else { continue };
            // Resolve the RHS in the environment at assignment time, even if
            // the module or imported symbol is subsequently rebound.
            let target = match rhs.kind() {
                "identifier" => Target::Value(text(rhs, src), None, stmt.start_byte()),
                "attribute" => match (field(rhs, "object", src), field(rhs, "attribute", src)) {
                    (Some(obj), Some(name)) => Target::Value(obj, Some(name), stmt.start_byte()),
                    _ => Target::Parameter,
                },
                _ => Target::Parameter,
            };
            self.python_bind(text(left, src), body, stmt, target);
        }
    }

    /// Record direct function values assigned by a Go short declaration,
    /// within this function body and only up to a later assignment.
    fn go_locals(&mut self, body: Node, src: &'a str) {
        let Some(stmts) = body.named_child(0).filter(|n| n.kind() == "statement_list") else { return };
        let mut cursor = stmts.walk();
        for stmt in stmts.named_children(&mut cursor) {
            if !matches!(stmt.kind(), "short_var_declaration" | "assignment_statement") {
                continue;
            }
            let Some(left) = stmt.child_by_field_name("left") else { continue };
            let Some(right) = stmt.child_by_field_name("right") else { continue };
            let mut names = left.walk();
            for (i, ident) in left.named_children(&mut names).enumerate() {
                if ident.kind() != "identifier" {
                    continue;
                }
                let key = text(ident, src);
                if let Some(bindings) = self.names.get_mut(key) {
                    for b in bindings.iter_mut().rev().take_while(|b| b.end == body.end_byte()) {
                        if matches!(b.target, Target::Selector(..)) {
                            b.end = stmt.end_byte();
                        }
                    }
                }
                let Some(rhs) = right.named_child(i as u32).filter(|n| n.kind() == "selector_expression") else { continue };
                let Some(pkg) = field(rhs, "operand", src) else { continue };
                let Some(name) = field(rhs, "field", src) else { continue };
                self.insert(key, stmt.end_byte(), body.end_byte(), Target::Selector(pkg, name));
            }
        }
    }

    pub(super) fn binding(&self, call: u32, name: &str, byte: usize, receiver: Option<&str>, imports: &[String]) -> Option<CallBinding> {
        let key = receiver.unwrap_or(name);
        if self.names.is_empty() || key.len() > 120 {
            return None;
        }
        let slot = |s: &str| imports.binary_search_by(|p| p.as_str().cmp(s)).ok().map(|i| i as u32);
        let shadow = || Some(CallBinding { call, import: None, rename: None, submodule: false });
        let mut submodule = false;
        let mut resolve_member = |object| match object {
            Target::Module(spec) => slot(spec),
            Target::From(spec, item) => {
                submodule = true;
                let sep = if spec.ends_with('.') { "" } else { "." };
                slot(&format!("{spec}{sep}{item}"))
            }
            _ => None,
        };
        let (module, target) = match (receiver, self.lookup(key, byte)?) {
            (None, Target::Parameter) => return shadow(),
            (Some(_), Target::Parameter | Target::Value(..)) => {
                if self.names[key].iter().any(|s| matches!(s.target, Target::Module(_) | Target::From(..))) {
                    return shadow();
                }
                return None;
            }
            (Some(_), object) => (resolve_member(object)?, name),
            (None, Target::Import(spec, original) | Target::From(spec, original)) => (slot(spec)?, original),
            (None, Target::Value(key, member, at)) => match (self.lookup(key, at), member) {
                (Some(Target::From(spec, original)), None) => (slot(spec)?, original),
                (Some(obj), Some(member)) => {
                    let Some(module) = resolve_member(obj) else { return shadow() };
                    (module, member)
                }
                _ => return shadow(),
            },
            (None, Target::Selector(pkg, member)) => {
                let Target::Module(spec) = self.lookup(pkg, byte)? else { return None };
                (slot(spec)?, member)
            }
            _ => return None,
        };
        Some(CallBinding { call, import: Some(module), rename: (target != name).then(|| Box::from(target)), submodule })
    }
}
