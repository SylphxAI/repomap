//! Review Python module functions separately from graph traversal. An edge isn't
//! a call site (several calls can share one edge; top-level calls have none).
mod scope;
mod signature;

use super::{tree, Diagnostic, Index, Lang, Verification};
use scope::{Modules, Scopes};
use signature::{Arguments, Signature};
use std::collections::{BTreeMap, HashMap};
use tree_sitter::{Node, Point, Tree};

struct Change {
    name: String,
    file: u32,
    line: usize,
    before: Signature,
    after: Signature,
}

#[derive(Default)]
pub(super) struct Changes(Vec<Change>);

fn site(path: &str, at: Point, kind: &'static str, detail: String) -> Diagnostic {
    Diagnostic { file: path.into(), line: at.row as u32 + 1, column: Some(at.column as u32 + 1), kind, detail }
}

fn incomplete(report: &mut Verification, path: &str, at: Point, reason: String) {
    report.skipped += 1;
    report.incomplete.push(site(path, at, "incomplete", reason));
}

// Keep duplicate definitions ambiguous rather than pairing overloads by order.
fn definitions<'a>(tree: &'a Tree, src: &'a str) -> BTreeMap<&'a str, Vec<Node<'a>>> {
    let mut defs = BTreeMap::<_, Vec<_>>::new();
    let mut stack = vec![tree.root_node()];
    while let Some(node) = stack.pop() {
        match node.kind() {
            "function_definition" => {
                if let Some(name) = node.child_by_field_name("name") {
                    defs.entry(&src[name.byte_range()]).or_default().push(node);
                }
            }
            "class_definition" => {}
            _ => stack.extend(node.named_children(&mut node.walk()).filter(|n| n.child_count() > 0)),
        }
    }
    defs
}

fn parameters<'a>(defs: &[Node], src: &'a str) -> Vec<&'a str> {
    defs.iter().filter_map(|d| d.child_by_field_name("parameters").map(|p| &src[p.byte_range()])).collect()
}

impl Changes {
    pub(super) fn compare(
        &mut self,
        file: u32,
        path: &str,
        (now, src): (&Tree, &str),
        (old, prior): (Option<&Tree>, &str),
        report: &mut Verification,
    ) {
        let Some(old) = old else {
            incomplete(report, path, Point::default(), "base parser unavailable".into());
            return;
        };
        let before = definitions(old, prior);
        for (name, defs) in definitions(now, src) {
            let Some(previous) = before.get(name) else { continue };
            if parameters(previous, prior) == parameters(&defs, src) {
                continue;
            }
            let parse = |nodes: &[Node], text: &str| {
                let [def] = nodes else { return None };
                if def.parent()?.kind() != "module" {
                    return None;
                }
                Signature::parse(def.child_by_field_name("parameters")?, text)
            };
            let def = defs[0];
            match (parse(previous, prior), parse(&defs, src)) {
                (Some(before), Some(after)) if before == after => {}
                (Some(before), Some(after)) => {
                    self.0.push(Change { name: name.into(), file, line: def.start_position().row + 1, before, after });
                }
                _ => incomplete(
                    report,
                    path,
                    def.start_position(),
                    format!("{name}: decorated, conditional, duplicate or unsupported signature"),
                ),
            }
        }
    }

    pub(super) fn review(self, index: &Index, report: &mut Verification) {
        if self.0.is_empty() {
            return;
        }
        let modules = Modules::from_index(index);
        let mut files = HashMap::new();
        let mut calls = Vec::new();
        for id in modules.callers(&self.0) {
            let path = &index.files[id as usize].path;
            let parsed = index.verified_source(id).ok().and_then(|src| Some((tree(Lang::Python, &src)?, src)));
            let Some((tree, src)) = parsed else {
                incomplete(report, path, Point::default(), "could not verify Python source".into());
                continue;
            };
            if tree.root_node().has_error() {
                incomplete(report, path, Point::default(), "could not fully parse Python source".into());
            }
            let scopes = Scopes::collect_scopes(&modules, id, tree.root_node(), &src, &self.0, &mut calls);
            files.insert(id, scopes);
        }
        for call in calls {
            let path = &index.files[call.file as usize].path;
            let target = match call.resolve(&files) {
                Ok(Some(i)) => &self.0[i],
                Ok(None) => continue,
                Err(reason) => {
                    incomplete(report, path, call.at, format!("{}: {reason}", call.name));
                    continue;
                }
            };
            let name = &target.name;
            let location = format!("{}:{}", index.files[target.file as usize].path, target.line);
            let Some(args) = call.args else {
                incomplete(report, path, call.at, format!("{name} ({location}): unpacked or unsupported arguments"));
                continue;
            };
            report.checked_calls += 1;
            match target.after.conflict(&args) {
                None => report.python_calls.push(site(path, call.at, "valid", format!("{name} binds ({location})"))),
                Some((_, msg)) if target.before.conflict(&args).is_some() => {
                    report.python_calls.push(site(
                        path,
                        call.at,
                        "preexisting",
                        format!("{name} {msg}; also invalid against base ({location})"),
                    ));
                }
                Some((kind, msg)) => {
                    report.diagnostics.insert(site(path, call.at, kind, format!("{name} {msg} ({location})")));
                }
            }
        }
        report.python_calls.sort();
        report.incomplete.sort();
    }
}
