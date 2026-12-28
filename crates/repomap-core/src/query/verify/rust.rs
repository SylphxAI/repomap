//! Under the clean-base assumption only the added constructors can create
//! holes. Resolve the outer pattern, not arbitrary identifiers in an arm.
#![forbid(unsafe_code)]

use super::*;
use tree_sitter::Node;

type Names = BTreeSet<String>;

#[derive(Default)]
pub(super) struct Changes(Vec<Addition>);

struct Addition {
    file: String,
    line: u32,
    module: String,
    name: String,
    old: Names,
    added: Names,
    conditional: bool,
    ambiguous: bool,
    sites: Vec<(String, Diagnostic)>,
}

fn children(n: Node<'_>) -> impl Iterator<Item = Node<'_>> {
    (0..n.child_count()).filter_map(move |i| n.child(i)).filter(|n| !n.is_extra())
}

fn ancestors(n: Node<'_>) -> impl Iterator<Item = Node<'_>> {
    std::iter::successors(Some(n), Node::parent)
}

fn field<'a>(n: Node<'_>, k: &str, s: &'a str) -> &'a str {
    n.child_by_field_name(k).map_or("", |a| &s[a.byte_range()])
}

fn visit(t: &Tree, mut f: impl FnMut(Node<'_>)) {
    let mut stack = vec![t.root_node()];
    while let Some(n) = stack.pop() {
        f(n);
        stack.extend(n.named_children(&mut n.walk()));
    }
}

fn module(path: &str, n: Node<'_>, s: &str) -> String {
    let stem = path.strip_suffix(".rs").unwrap_or(path);
    let mut parts = stem.split('/').collect::<Vec<_>>();
    if matches!(parts.last(), Some(&"mod" | &"lib" | &"main")) {
        parts.pop();
    }
    let mods = ancestors(n).filter(|m| m.kind() == "mod_item").map(|m| field(m, "name", s)).collect::<Vec<_>>();
    parts.extend(mods.into_iter().rev());
    parts.join("::")
}

fn conditional(n: Node<'_>, s: &str) -> bool {
    let cfg = |a: Node<'_>| {
        if !matches!(a.kind(), "attribute_item" | "inner_attribute_item") {
            return false;
        }
        let text = &s[a.byte_range()];
        text.split(|c: char| !c.is_alphanumeric() && c != '_').any(|word| word == "cfg")
    };
    let attrs = std::iter::successors(n.prev_named_sibling(), Node::prev_named_sibling)
        .take_while(|a| a.is_extra() || a.kind() == "attribute_item");
    attrs.into_iter().any(cfg)
        || (matches!(n.kind(), "match_arm" | "source_file" | "declaration_list")
            && children(n).any(|a| (n.kind() == "match_arm" || a.kind() == "inner_attribute_item") && cfg(a)))
}

fn variants(n: Node<'_>, s: &str) -> Names {
    n.child_by_field_name("body")
        .into_iter()
        .flat_map(children)
        .filter(|v| v.kind() == "enum_variant")
        .map(|v| field(v, "name", s).to_owned())
        .collect()
}

impl Changes {
    pub(super) fn compare(&mut self, file: &str, old: &Tree, before: &str, new: &Tree, after: &str) {
        if !before.contains("enum") || !after.contains("enum") {
            return;
        }
        let mut base = BTreeMap::new();
        visit(old, |n| {
            if n.kind() == "enum_item" {
                base.insert((module(file, n, before), field(n, "name", before)), variants(n, before));
            }
        });
        visit(new, |n| {
            if n.kind() != "enum_item" {
                return;
            }
            let name = field(n, "name", after);
            let module = module(file, n, after);
            let Some(prior) = base.get(&(module.clone(), name)) else { return };
            let now = variants(n, after);
            let added: Names = now.difference(prior).cloned().collect();
            if added.is_empty() {
                return;
            }
            let conditional = ancestors(n).any(|p| conditional(p, after))
                || n.child_by_field_name("body")
                    .into_iter()
                    .flat_map(children)
                    .any(|v| v.kind() == "enum_variant" && added.contains(field(v, "name", after)) && conditional(v, after));
            self.0.push(Addition {
                file: file.into(),
                line: n.start_position().row as u32 + 1,
                module,
                name: name.into(),
                old: prior.clone(),
                added,
                conditional: conditional || !prior.is_subset(&now) || old.root_node().has_error() || new.root_node().has_error(),
                ambiguous: false,
                sites: Vec::new(),
            });
        });
    }

    pub(super) fn review(mut self, index: &Index, report: &mut Verification) -> Result<(), String> {
        if self.0.is_empty() {
            return Ok(());
        }
        for edit in &mut self.0 {
            edit.ambiguous = index.symbols.iter().filter(|s| s.kind == crate::parse::Kind::Enum && s.name == edit.name).count() > 1;
        }
        // An out-of-line module inherits its declaration's configuration.
        let mut modules = Names::new();

        for (i, f) in index.files.iter().enumerate().filter(|(_, f)| f.lang == Some(Lang::Rust)) {
            let s = index.verified_source(i as u32).map_err(|e| e.to_string())?;
            let has_cfg = s.contains("cfg") && s.contains("mod");
            if !has_cfg && !s.contains("match") {
                continue;
            }
            let t = tree(Lang::Rust, &s).ok_or("Rust parser unavailable")?;
            if has_cfg {
                visit(&t, |n| {
                    if n.kind() == "mod_item" && ancestors(n).any(|p| conditional(p, &s)) {
                        modules.insert(module(&f.path, n, &s));
                    }
                });
            }
            visit(&t, |n| {
                if n.kind() != "match_expression" {
                    return;
                }
                let scope = Scope::new(n, &s);
                for edit in &mut self.0 {
                    edit.check(n, &scope, &f.path, &s, f.is_test);
                }
            });
        }
        // Module declarations can occur after consumers in index order.
        // Defer only candidate sites, never the entire repository's trees.
        let gated = |name: &str| modules.iter().any(|m| name == m || name.strip_prefix(m).is_some_and(|tail| tail.starts_with("::")));
        for edit in self.0 {
            if !edit.sites.is_empty() {
                let disabled = gated(&edit.module);
                for (module, mut d) in edit.sites {
                    if disabled || gated(&module) {
                        d.kind = "rust_variant_unresolved";
                    }
                    match d.kind {
                        "rust_missing_variant" => {
                            report.diagnostics.insert(d);
                        }
                        "rust_variant_covered" => {
                            report.rust_matches.insert(d);
                        }
                        _ => report.incomplete.push(d),
                    }
                }
                continue;
            }
            for v in &edit.added {
                let d = Diagnostic {
                    file: edit.file.clone(),
                    line: edit.line,
                    column: None,
                    kind: "rust_variant_unresolved",
                    detail: format!("{}::{v}: no resolved match sites", edit.name),
                };
                report.incomplete.push(d);
            }
        }
        Ok(())
    }
}

// Collect lexical names only from the containing block/module. A sibling
// function's imports must never change this match's resolution.
#[derive(Default)]
struct Scope {
    aliases: BTreeMap<String, String>,
    globs: Names,
    subject: String,
}

fn type_path(s: &str) -> String {
    s.split('<')
        .next()
        .unwrap_or_default()
        .trim_start_matches(['&', '*', ' '])
        .trim_start_matches("mut ")
        .trim_end_matches(':')
        .replace(' ', "")
}

impl Scope {
    fn new(site: Node<'_>, s: &str) -> Self {
        let mut scope = Scope::default();
        let mut value = field(site, "value", s).trim_start_matches(['&', '*', ' ']).trim_start_matches("mut ");
        for p in ancestors(site) {
            match p.kind() {
                "impl_item" => {
                    scope.aliases.insert("Self".into(), type_path(field(p, "type", s)));
                }
                "function_item" => {
                    if value == "self" {
                        scope.subject = "Self".into();
                    }
                    for arg in p.child_by_field_name("parameters").into_iter().flat_map(children) {
                        if !value.is_empty() && field(arg, "pattern", s) == value {
                            scope.subject = type_path(field(arg, "type", s));
                        }
                    }
                }
                "block" | "declaration_list" | "source_file" => {
                    for decl in children(p) {
                        match decl.kind() {
                            "let_declaration"
                                if !value.is_empty() && decl.end_byte() <= site.start_byte() && field(decl, "pattern", s) == value =>
                            {
                                scope.subject = type_path(field(decl, "type", s));
                                value = "";
                            }
                            "type_item" => {
                                scope.aliases.entry(field(decl, "name", s).into()).or_insert_with(|| type_path(field(decl, "type", s)));
                            }
                            "use_declaration" => {
                                if let Some(arg) = decl.child_by_field_name("argument") {
                                    scope.import(arg, s);
                                }
                            }
                            _ => {}
                        }
                    }
                    if p.parent().is_some_and(|p| p.kind() == "mod_item") {
                        break;
                    }
                }
                _ => {}
            }
        }
        scope
    }

    fn import(&mut self, arg: Node<'_>, s: &str) {
        let mut stack = vec![(arg, String::new())];
        while let Some((n, prefix)) = stack.pop() {
            match n.kind() {
                "scoped_use_list" => {
                    if let Some(list) = n.child_by_field_name("list") {
                        stack.push((list, format!("{prefix}{}::", field(n, "path", s))));
                    }
                }
                "use_list" => stack.extend(children(n).filter(|c| c.is_named()).map(|c| (c, prefix.clone()))),
                "use_wildcard" => {
                    self.globs.insert(format!("{prefix}{}", &s[n.byte_range()]).trim_end_matches(['*', ':']).to_owned());
                }
                _ => {
                    let (name, target) = if n.kind() == "use_as_clause" {
                        (field(n, "alias", s), field(n, "path", s))
                    } else {
                        let path = &s[n.byte_range()];
                        (path.rsplit("::").next().unwrap_or_default(), path)
                    };
                    if target == "self" {
                        let path = prefix.trim_end_matches(':');
                        let alias = if name == "self" { path.rsplit("::").next().unwrap_or_default() } else { name };
                        self.aliases.entry(alias.into()).or_insert_with(|| path.to_owned());
                    } else {
                        self.aliases.entry(name.into()).or_insert_with(|| format!("{prefix}{target}"));
                    }
                }
            }
        }
    }

    fn resolve(&self, path: &str) -> String {
        let mut result = path.to_owned();
        for _ in 0..8 {
            let first = result.split("::").next().unwrap_or_default();
            let Some(prefix) = self.aliases.get(first) else { break };
            if prefix.split("::").next() == Some(first) {
                break;
            }
            result = format!("{prefix}{}", &result[first.len()..]);
        }
        result
    }
}

#[derive(Default)]
struct Coverage {
    related: bool,
    uncertain: bool,
    wildcard: bool,
    handled: Names,
    partial: Names,
    possible: bool,
}

impl Addition {
    fn owns(&self, path: &str, local: &str) -> bool {
        let (prefix, name) = path.rsplit_once("::").unwrap_or(("", path));
        if name != self.name {
            return false;
        }
        let mut parent = local;
        let mut prefix = prefix;
        if prefix == "self" || prefix.starts_with("self::") {
            prefix = prefix.strip_prefix("self").unwrap().trim_start_matches(':');
        } else if prefix == "super" || prefix.starts_with("super::") {
            while prefix == "super" || prefix.starts_with("super::") {
                parent = parent.rsplit_once("::").map_or("", |(m, _)| m);
                prefix = prefix.strip_prefix("super").unwrap().trim_start_matches(':');
            }
        } else if prefix.is_empty() {
            return !self.ambiguous || local == self.module;
        } else {
            let qualifier = prefix.strip_prefix("crate::").unwrap_or(prefix);
            if qualifier == "crate" {
                return !self.ambiguous || self.module.ends_with("src") || self.module.is_empty();
            }
            return self.module == qualifier
                || self.module.ends_with(&format!("::{qualifier}"))
                || (!self.ambiguous && self.module.ends_with("src") && !prefix.starts_with("crate::"));
        }
        if prefix.is_empty() {
            parent == self.module
        } else {
            self.module == format!("{parent}::{prefix}")
        }
    }

    fn check(&mut self, n: Node<'_>, scope: &Scope, path: &str, s: &str, test: bool) {
        let local = module(path, n, s);
        let owns = |name: &str| self.owns(&scope.resolve(name), &local);
        let typed = owns(&scope.subject);
        let glob = scope.globs.iter().any(|g| owns(g));
        let arms = || n.child_by_field_name("body").into_iter().flat_map(children).filter(|a| a.kind() == "match_arm");
        // Specialize a unary constructor (e.g. Err(E::A)). Other outer
        // constructors are disjoint. Never combine unrelated payloads.
        let mut wrapper = None;
        let mut nested = false;
        for pat in arms().filter_map(|arm| arm.child_by_field_name("pattern")) {
            let mut work = vec![pat];
            while let Some(node) = work.pop() {
                if node.kind() == "scoped_identifier" && owns(field(node, "path", s)) {
                    let mut parents = ancestors(node).skip(1).take_while(|a| *a != pat);
                    if let Some(outer) = parents.find(|a| {
                        matches!(a.kind(), "tuple_pattern" | "tuple_struct_pattern" | "field_pattern")
                            && a.child_by_field_name("type") != Some(node)
                    }) {
                        nested = true;
                        if unary(outer).is_some() && outer.parent() == Some(pat) {
                            wrapper = Some(field(outer, "type", s));
                        }
                    }
                }
                work.extend(children(node).take_while(|n| n.kind() != "if").filter(|n| n.is_named()));
            }
        }
        let mut c = Coverage { related: typed, possible: nested, uncertain: nested && wrapper.is_none(), ..Default::default() };
        for arm in arms() {
            let Some(pat) = arm.child_by_field_name("pattern") else { continue };
            let guarded = pat.child_by_field_name("condition").is_some();
            if conditional(arm, s) {
                c.uncertain = true;
            }
            let mut stack: Vec<_> = children(pat).take_while(|p| p.kind() != "if").collect();
            while let Some(p) = stack.pop() {
                if let Some(wrapper) = wrapper.filter(|_| p.parent() == Some(pat)) {
                    if p.kind() == "tuple_struct_pattern" {
                        if field(p, "type", s) == wrapper {
                            if let Some(inner) = unary(p) {
                                stack.push(inner);
                            } else {
                                c.uncertain = true;
                            }
                        }
                        continue;
                    }
                    if !matches!(p.kind(), "_" | "identifier" | "scoped_identifier") {
                        c.uncertain = true;
                    }
                    if p.kind() == "scoped_identifier" || (p.kind() == "identifier" && s[p.byte_range()].starts_with(char::is_uppercase)) {
                        continue;
                    }
                }
                match p.kind() {
                    "or_pattern" | "reference_pattern" => stack.extend(children(p).filter(|p| p.is_named() || p.kind() == "_")),
                    "captured_pattern" => stack.extend(children(p).last()),
                    "_" | "mut_pattern" | "ref_pattern" => c.wildcard |= !guarded,
                    "tuple_pattern" if !children(p).any(|p| p.kind() == ",") => {
                        stack.extend(children(p).filter(|p| p.is_named() || p.kind() == "_"))
                    }
                    "identifier" | "scoped_identifier" | "tuple_struct_pattern" | "struct_pattern" => {
                        let ctor = p.child_by_field_name("type").unwrap_or(p);
                        let full = scope.resolve(&type_path(&s[ctor.byte_range()]));
                        let (owner, v) = full.rsplit_once("::").unwrap_or(("", &full));
                        let known = self.old.contains(v) || self.added.contains(v);
                        if self.owns(owner, &local) || (owner.is_empty() && known && (glob || typed)) {
                            c.related = true;
                            if !known {
                                c.uncertain = true;
                            }
                            if !guarded {
                                if self.added.contains(v) && !total_payload(p, s) {
                                    c.partial.insert(v.into());
                                } else {
                                    c.handled.insert(v.into());
                                }
                            }
                        } else if p.kind() == "identifier" && owner.is_empty() && v.starts_with(|c: char| c.is_lowercase() || c == '_') {
                            c.wildcard |= !guarded;
                        } else {
                            c.possible |= known;
                            c.uncertain = true;
                        }
                    }
                    _ => c.uncertain = true,
                }
            }
        }
        if !c.related && !c.possible {
            return;
        }

        let uncertain = !c.related || c.uncertain || self.conditional || n.has_error() || test || ancestors(n).any(|a| conditional(a, s));
        let remaining = self.old.difference(&c.handled).count() as u64;
        for v in &self.added {
            let uncertain = uncertain || (!c.wildcard && c.partial.contains(v) && !c.handled.contains(v));
            let state = crate::kernels::match_delta(uncertain.into(), c.wildcard.into(), c.handled.contains(v).into(), remaining);
            let d = Diagnostic {
                file: path.into(),
                line: n.start_position().row as u32 + 1,
                column: Some(n.start_position().column as u32 + 1),
                kind: match state {
                    2 => "rust_missing_variant",
                    1 => "rust_variant_covered",
                    _ => "rust_variant_unresolved",
                },
                detail: format!("{}::{v}", self.name),
            };
            self.sites.push((local.clone(), d));
        }
    }
}

// A repair like Added(0) is not evidence that Added(_) is handled.
fn total_payload(p: Node<'_>, s: &str) -> bool {
    if !matches!(p.kind(), "tuple_struct_pattern" | "struct_pattern") {
        return true;
    }
    let binding = |n: Node<'_>| match n.kind() {
        "_" | "remaining_field_pattern" | "mut_pattern" | "ref_pattern" => true,
        "identifier" => s[n.byte_range()].starts_with(|c: char| c.is_lowercase() || c == '_'),
        _ => false,
    };
    children(p).skip(1).all(|n| match n.kind() {
        "(" | ")" | "{" | "}" | "," | ".." => true,
        "field_pattern" => n.child_by_field_name("pattern").is_none_or(binding),
        _ => binding(n),
    })
}

fn unary(p: Node<'_>) -> Option<Node<'_>> {
    if p.kind() != "tuple_struct_pattern" {
        return None;
    }
    let mut args = children(p).skip(1).filter(|n| n.is_named() || n.kind() == "_");
    let first = args.next()?;
    args.next().is_none().then_some(first)
}
