//! Resolve names at their use, including local imports. Graph edges are ranked
//! guesses; a diagnostic needs a unique binding. No PYTHONPATH or project code.
use super::{Arguments, Change, Index, Lang};
use crate::graph::parent_dir;
use std::collections::{BTreeSet, HashMap};
use tree_sitter::{Node, Point};

pub(super) struct Modules<'a> {
    index: &'a Index,
    stems: HashMap<&'a str, Vec<u32>>,
}

fn stem(path: &str) -> &str {
    let path = path.rsplit_once('.').map_or(path, |(p, _)| p);
    path.strip_suffix("/__init__").unwrap_or(path)
}

fn short(path: &str) -> &str {
    path.rsplit('/').next().unwrap()
}

impl<'a> Modules<'a> {
    pub(super) fn from_index(index: &'a Index) -> Self {
        let mut stems = HashMap::<_, Vec<_>>::new();
        for (i, f) in index.files.iter().enumerate() {
            if f.lang == Some(Lang::Python) {
                stems.entry(short(stem(&f.path))).or_default().push(i as u32);
            }
        }
        Self { index, stems }
    }

    fn resolve(&self, file: u32, spec: &str) -> Vec<u32> {
        let tail = spec.trim_start_matches('.');
        let dots = spec.len() - tail.len();
        let module = tail.replace('.', "/");
        let mut dir = parent_dir(&self.index.files[file as usize].path);
        let at = |root: &str| {
            let base = match (root, module.as_str()) {
                ("", _) => module.clone(),
                (_, "") => root.to_string(),
                _ => format!("{root}/{module}"),
            };
            ["/__init__.py", ".py", "/__init__.pyi", ".pyi"].iter().find_map(|ext| self.index.path_ix.get(&format!("{base}{ext}")).copied())
        };
        if dots > 0 {
            for _ in 1..dots {
                if dir.is_empty() {
                    return vec![];
                }
                dir = parent_dir(dir);
            }
            return at(dir).into_iter().collect();
        }
        let Some(ids) = self.stems.get(short(&module)) else { return vec![] };
        if let Some(id) = at("").or_else(|| at("src")) {
            return vec![id];
        }
        while !dir.is_empty() {
            if let Some(id) = at(dir) {
                return vec![id];
            }
            dir = parent_dir(dir);
        }
        // Never pick a closest neighbour among competing suffixes.
        let suffix = format!("/{module}");
        ids.iter().copied().filter(|&i| stem(&self.index.files[i as usize].path).ends_with(&suffix)).collect()
    }

    // Only reparse the changed modules and their reverse import closure. In
    // particular, a file with many calls but no relevant imports costs no I/O.
    pub(super) fn callers(&self, changes: &[Change]) -> BTreeSet<u32> {
        let mut incoming = HashMap::<u32, Vec<u32>>::new();
        for (file, imports) in self.index.imports_raw.iter().enumerate() {
            if self.index.files[file].lang != Some(Lang::Python) {
                continue;
            }
            for spec in imports {
                let spec = compact(spec);
                for id in self.resolve(file as u32, &spec) {
                    incoming.entry(id).or_default().push(file as u32);
                }
            }
        }
        let mut queue: Vec<_> = changes.iter().map(|c| c.file).collect();
        let mut files = BTreeSet::new();
        while let Some(file) = queue.pop() {
            if files.insert(file) {
                if let Some(next) = incoming.remove(&file) {
                    queue.extend(next);
                }
            }
        }
        files
    }
}

fn compact(text: &str) -> String {
    text.split_whitespace().collect()
}

#[derive(PartialEq, Eq)]
enum Binding {
    Other,
    Changed(usize),
    // `import a.b` binds a but identifies the module a.b. `from a import b`
    // might introduce a function, or a module (including a namespace child).
    Import { prefix: String, file: u32, member: Option<String> },
}

#[derive(Default)]
struct Scope {
    parent: Option<usize>,
    class: bool,
    names: HashMap<String, Vec<Binding>>,
    wildcards: Vec<u32>,
    has_wildcard: bool,
    globals: BTreeSet<String>,
}

impl Scope {
    fn bind(&mut self, local: &str, value: Binding) {
        let bindings = self.names.entry(local.into()).or_default();
        if !bindings.contains(&value) {
            bindings.push(value);
        }
    }

    fn bind_pattern(&mut self, node: Node, src: &str) {
        let mut stack = vec![node];
        while let Some(n) = stack.pop() {
            match n.kind() {
                "identifier" => self.bind(&src[n.byte_range()], Binding::Other),
                "parameters"
                | "lambda_parameters"
                | "pattern_list"
                | "tuple_pattern"
                | "list_pattern"
                | "list_splat_pattern"
                | "dictionary_splat_pattern"
                | "as_pattern_target"
                | "expression_list"
                | "tuple"
                | "list" => stack.extend(n.named_children(&mut n.walk())),
                "default_parameter" | "typed_default_parameter" => stack.extend(n.child_by_field_name("name")),
                "typed_parameter" => stack.extend(n.named_child(0)),
                _ => {}
            }
        }
    }

    fn import(&mut self, modules: &Modules, file: u32, node: Node, src: &str) {
        let from = node.child_by_field_name("module_name").map(|m| compact(&src[m.byte_range()]));
        let origins = from.as_ref().map(|s| modules.resolve(file, s)).unwrap_or_default();
        if node.named_children(&mut node.walk()).any(|n| n.kind() == "wildcard_import") {
            self.has_wildcard = true;
            self.wildcards.extend(origins.iter().copied());
        }
        for item in node.children_by_field_name("name", &mut node.walk()) {
            let name = compact(&src[item.child_by_field_name("name").unwrap_or(item).byte_range()]);
            let alias = item.child_by_field_name("alias").map(|n| &src[n.byte_range()]);
            let head = name.split('.').next().unwrap();
            let local = alias.unwrap_or(head);
            let mut found = false;
            if let Some(ref spec) = from {
                for &id in &origins {
                    found = true;
                    self.bind(local, Binding::Import { prefix: String::new(), file: id, member: Some(name.clone()) });
                }
                let dot = if spec.ends_with('.') { "" } else { "." };
                for id in modules.resolve(file, &format!("{spec}{dot}{name}")) {
                    found = true;
                    self.bind(local, Binding::Import { prefix: String::new(), file: id, member: None });
                }
            } else {
                for id in modules.resolve(file, &name) {
                    found = true;
                    let prefix = if alias.is_some() { "" } else { &name[head.len()..] };
                    self.bind(local, Binding::Import { prefix: prefix.into(), file: id, member: None });
                }
            }
            if !found {
                self.bind(local, Binding::Other);
            }
        }
    }
}

pub(super) struct Scopes(Vec<Scope>);

pub(super) struct Call {
    pub(super) file: u32,
    pub(super) at: Point,
    pub(super) name: String,
    pub(super) args: Option<Arguments>,
    scope: usize,
    indirect: bool,
}

fn dotted(mut node: Node, src: &str) -> Option<String> {
    let mut parts = Vec::new();
    loop {
        match node.kind() {
            "parenthesized_expression" => node = node.named_children(&mut node.walk()).find(|n| !n.is_extra())?,
            "identifier" => {
                parts.push(&src[node.byte_range()]);
                parts.reverse();
                return Some(parts.join("."));
            }
            "attribute" => {
                parts.push(&src[node.child_by_field_name("attribute")?.byte_range()]);
                node = node.child_by_field_name("object")?;
            }
            _ => return None,
        }
    }
}

impl Scopes {
    pub(super) fn collect_scopes(modules: &Modules, file: u32, root: Node, src: &str, changes: &[Change], calls: &mut Vec<Call>) -> Self {
        let mut scopes = vec![Scope::default()];
        let mut stack = vec![(root, 0)];
        while let Some((node, id)) = stack.pop() {
            let scope = &mut scopes[id];
            match node.kind() {
                "class_definition" | "function_definition" | "lambda" => {
                    if let Some(n) = node.child_by_field_name("name") {
                        let name = &src[n.byte_range()];
                        let changed = changes
                            .iter()
                            .position(|c| id == 0 && c.file == file && c.name == name && c.line == node.start_position().row + 1);
                        scope.bind(name, changed.map(Binding::Changed).unwrap_or(Binding::Other));
                    }
                    // Defaults and decorators run outside the new scope. Methods
                    // capture the enclosing function/module, not the class dict.
                    let mut child = Scope {
                        parent: if scope.class { scope.parent } else { Some(id) },
                        class: node.kind() == "class_definition",
                        ..Default::default()
                    };
                    if let Some(params) = node.child_by_field_name("parameters") {
                        child.bind_pattern(params, src);
                    }
                    let body = node.child_by_field_name("body");
                    let inner = scopes.len();
                    scopes.push(child);
                    stack.extend(
                        node.named_children(&mut node.walk())
                            .filter(|n| n.child_count() > 0)
                            .map(|n| (n, if Some(n) == body { inner } else { id })),
                    );
                    continue;
                }
                "generator_expression" | "list_comprehension" | "set_comprehension" | "dictionary_comprehension" => {
                    // The first iterable runs *before* entering comprehension scope.
                    let parent = if scope.class { scope.parent } else { Some(id) };
                    let inner = scopes.len();
                    scopes.push(Scope { parent, ..Default::default() });
                    let mut first = true;
                    for n in node.named_children(&mut node.walk()) {
                        if first && n.kind() == "for_in_clause" {
                            first = false;
                            if let Some(lhs) = n.child_by_field_name("left") {
                                scopes[inner].bind_pattern(lhs, src);
                            }
                            stack.extend(n.children_by_field_name("right", &mut n.walk()).map(|rhs| (rhs, id)));
                        } else {
                            stack.push((n, inner));
                        }
                    }
                    continue;
                }
                "import_statement" | "import_from_statement" => {
                    scope.import(modules, file, node, src);
                    continue;
                }
                "global_statement" => {
                    scope.globals.extend(
                        node.named_children(&mut node.walk()).filter(|n| n.kind() == "identifier").map(|n| src[n.byte_range()].into()),
                    );
                }
                "case_pattern" => {
                    if let Some(n) = node.named_child(0).filter(|n| n.kind() == "dotted_name" && n.named_child_count() == 1) {
                        scope.bind(&src[n.byte_range()], Binding::Other);
                    }
                }
                "assignment" | "augmented_assignment" | "for_statement" | "for_in_clause" | "named_expression" | "as_pattern" => {
                    let field = match node.kind() {
                        "named_expression" => "name",
                        "as_pattern" => "alias",
                        _ => "left",
                    };
                    if let Some(lhs) = node.child_by_field_name(field) {
                        scope.bind_pattern(lhs, src);
                    }
                }
                "call" => {
                    if let Some(func) = node.child_by_field_name("function") {
                        if let Some(name) = dotted(func, src) {
                            let args = node.child_by_field_name("arguments").and_then(|n| Arguments::parse(n, src));
                            calls.push(Call { file, scope: id, at: func.start_position(), name, args, indirect: false });
                        }
                    }
                }
                _ => {}
            }
            // Passing, returning or assigning the callable can hide subsequent
            // calls. Report the escape rather than guessing about its users.
            let value = match node.kind() {
                "assignment" => node.child_by_field_name("right"),
                "named_expression" | "keyword_argument" | "default_parameter" | "typed_default_parameter" => {
                    node.child_by_field_name("value")
                }
                _ => None,
            };
            let values = matches!(node.kind(), "return_statement" | "argument_list" | "conditional_expression" | "list" | "tuple");
            for n in node.named_children(&mut node.walk()) {
                if values || Some(n) == value {
                    if let Some(name) = dotted(n, src) {
                        calls.push(Call { file, scope: id, at: n.start_position(), name, args: None, indirect: true });
                    }
                }
                if n.child_count() > 0 {
                    stack.push((n, id));
                }
            }
        }
        Self(scopes)
    }
}

impl Call {
    pub(super) fn resolve(&self, files: &HashMap<u32, Scopes>) -> Result<Option<usize>, &'static str> {
        let mut todo = vec![(self.file, self.scope, self.name.clone(), false)];
        let mut found = None;
        let mut seen = BTreeSet::new();
        while let Some((file, id, name, mut uncertain)) = todo.pop() {
            let Some(scopes) = files.get(&file) else { continue };
            if !seen.insert((file, id, name.clone(), uncertain)) {
                continue;
            }
            if seen.len() > 128 {
                return Err("unresolved import chain");
            }
            let scope = &scopes.0[id];
            let head = name.split('.').next().unwrap();
            let tail = &name[head.len()..];
            if id != 0 && scope.globals.contains(head) {
                uncertain |= scope.names.contains_key(head);
                todo.push((file, 0, name, uncertain));
                continue;
            }
            uncertain |= scope.has_wildcard;
            for &origin in &scope.wildcards {
                todo.push((origin, 0, name.clone(), true));
            }
            let Some(bindings) = scope.names.get(head) else {
                if let Some(parent) = scope.parent {
                    todo.push((file, parent, name, uncertain));
                }
                continue;
            };
            uncertain |= bindings.len() > 1 && bindings.iter().any(|b| matches!(b, Binding::Other | Binding::Changed(_)));
            for b in bindings {
                match b {
                    Binding::Changed(i) if tail.is_empty() => {
                        if self.indirect {
                            return Err("indirect reference; calls through values are not checked");
                        }
                        if uncertain || found.is_some_and(|j| j != *i) {
                            return Err("ambiguous binding or wildcard import");
                        }
                        found = Some(*i);
                    }
                    Binding::Import { prefix, file, member } => {
                        let Some(rest) = tail.strip_prefix(prefix) else { continue };
                        let next = match member {
                            Some(m) => format!("{m}{rest}"),
                            None if self.indirect && rest.is_empty() => {
                                // Passing the module itself (e.g. to getattr) escapes
                                // all of its exports, including possible re-exports.
                                if files.contains_key(file) {
                                    return Err("indirect module reference; dynamic calls are not checked");
                                }
                                continue;
                            }
                            None => {
                                let Some(attr) = rest.strip_prefix('.') else { continue };
                                attr.to_string()
                            }
                        };
                        let competing = bindings.iter().any(|other| matches!(other, Binding::Import { prefix: p, member: m, .. } if other != b && p == prefix && m.is_some() == member.is_some()));
                        todo.push((*file, 0, next, uncertain || competing));
                    }
                    _ => {}
                }
            }
        }
        Ok(found)
    }
}
