//! Compare indexed bytes with Git objects. No checkout, external diffs,
//! text conversion, clean filters or test runner invocation.
mod python;
mod rust;

use super::*;
use crate::index::command;
use crate::lang::Lang;
use std::collections::{BTreeMap, BTreeSet};
use tree_sitter::{Parser, Tree};

#[derive(Debug, Serialize, PartialEq, Eq, PartialOrd, Ord)]
pub struct Diagnostic {
    pub file: String,
    pub line: u32,
    /// One-based UTF-8 byte column for individually resolved sites.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub column: Option<u32>,
    pub kind: &'static str,
    pub detail: String,
}

#[derive(Debug, Default, Serialize)]
pub struct Verification {
    pub diagnostics: BTreeSet<Diagnostic>,
    /// Non-breaking calls to edited Python module functions.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub python_calls: Vec<Diagnostic>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub incomplete: Vec<Diagnostic>,
    /// Sites covered by an unguarded catch-all or explicit new arm.
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub rust_matches: BTreeSet<Diagnostic>,
    pub checked_calls: usize,
    pub skipped: usize,
    pub removed: Vec<String>,
}

fn tree(language: Lang, src: &str) -> Option<Tree> {
    let mut p = Parser::new();
    p.set_language(&language.grammar()).ok()?;
    p.parse(src, None)
}

use crate::parse::arity::fixed_arity;

fn signature(t: &Tree, src: &str, span: std::ops::Range<usize>) -> Option<usize> {
    let node = t.root_node().named_descendant_for_byte_range(span.start, span.end)?;
    let args = node.child_by_field_name("parameters")?;
    fixed_arity(args, src, true)
}

pub(super) fn base_tree(root: &std::path::Path, base: &str) -> Result<Vec<u8>, String> {
    let out = command(root).args(["ls-tree", "-rz", "--end-of-options", base, "--", "."]).output().map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err("cannot resolve Git base tree".into());
    }
    Ok(out.stdout)
}

impl Index {
    pub(super) fn changes(&self, tree_bytes: &[u8]) -> Result<(Vec<Target>, Verification), String> {
        let mut report = Verification::default();
        let mut targets = Vec::new();
        let listing = std::str::from_utf8(tree_bytes).map_err(|_| "non-UTF-8 Git path")?;
        let mut blobs = BTreeMap::new();
        for row in listing.split_terminator('\0') {
            let (meta, path) = row.split_once('\t').ok_or("invalid Git tree")?;
            if !meta.starts_with("100") {
                continue;
            }
            let hash = meta.split_whitespace().last().ok_or("missing Git blob")?;
            if hash.len() != 40 {
                return Err("unsupported Git object format".into());
            }
            blobs.insert(path, hash);
        }
        let mut rust = rust::Changes::default();
        let mut python = python::Changes::default();
        let mut parsed = HashMap::new();
        for (i, f) in self.files.iter().enumerate() {
            let id = i as u32;
            let old = blobs.remove(f.path.as_str());
            if old.is_some_and(|v| v == f.blob) {
                continue;
            }
            let src = self.verified_source(id).map_err(|e| e.to_string())?;
            let prior = old.map(|oid| self.blob(oid)).transpose()?.unwrap_or_default();
            let before = crate::parse::extract(&f.path, f.lang, &prior);
            self.lost(&f.path, &before, Some(id), &mut report);
            let start = targets.len();
            if let Some(lang) = f.lang {
                let t = tree(lang, &src).ok_or("parser unavailable")?;
                if t.root_node().has_error() && lang != Lang::Kotlin {
                    report.diagnostics.insert(Diagnostic {
                        column: None,
                        file: f.path.clone(),
                        line: 1,
                        kind: "syntax",
                        detail: "parser reported invalid syntax".into(),
                    });
                }
                let old_tree = tree(lang, &prior);
                if lang == Lang::Python {
                    python.compare(id, &f.path, (&t, &src), (old_tree.as_ref(), &prior), &mut report);
                }
                if let (Lang::Rust, Some(old)) = (lang, &old_tree) {
                    rust.compare(&f.path, old, &prior, &t, &src);
                }
                for s in self.file_symbols(id) {
                    let sym = &self.symbols[s];
                    let mut prev = before.symbols.iter().filter(|p| p.name == sym.name && p.owner == sym.owner && p.kind == sym.kind);
                    let p = prev.next();
                    if p.is_some_and(|p| prior.get(p.bytes.clone()) == src.get(sym.bytes.clone())) {
                        continue;
                    }
                    if !sym.kind.is_container() {
                        targets.push(Target::Symbol(s as u32));
                    }
                    if !sym.kind.is_callable() {
                        continue;
                    }
                    if lang == Lang::Python && p.is_some() && sym.parent.is_none() && sym.owner.is_none() {
                        continue; // Python module calls need site identity, not deduplicated graph edges.
                    }
                    if !matches!(lang, Lang::Python | Lang::Rust | Lang::Go | Lang::TypeScript | Lang::Tsx) || prev.next().is_some() {
                        report.skipped += 1;
                        continue;
                    }
                    let Some(now) = signature(&t, &src, sym.bytes.clone()) else {
                        report.skipped += 1;
                        continue;
                    };
                    let was = old_tree.as_ref().and_then(|t| signature(t, &prior, p?.bytes.clone()));
                    if was == Some(now) {
                        continue;
                    }
                    for &e in &self.sym_in[s] {
                        let edge = &self.sym_edges[e as usize];
                        let caller = &self.symbols[edge.from as usize];
                        if edge.kind != EdgeKind::Calls || self.files[caller.file as usize].lang != Some(lang) {
                            continue;
                        }
                        let entry = parsed.entry(caller.file).or_insert_with(|| {
                            let body = self.verified_source(caller.file).ok()?;
                            Some((tree(lang, &body)?, body))
                        });
                        let Some((ast, body)) = entry else {
                            report.skipped += 1;
                            continue;
                        };
                        let Some(root) = ast.root_node().named_descendant_for_byte_range(caller.bytes.start, caller.bytes.end) else {
                            continue;
                        };
                        let mut stack = vec![root];
                        while let Some(node) = stack.pop() {
                            stack.extend(node.named_children(&mut node.walk()));
                            if !matches!(node.kind(), "call" | "call_expression") {
                                continue;
                            }
                            let Some(func) = node.child_by_field_name("function") else { continue };
                            let text = &body[func.byte_range()];
                            if text.rsplit(['.', ':']).next() != Some(&sym.name) {
                                continue;
                            }
                            let Some(n) = node.child_by_field_name("arguments").and_then(|a| fixed_arity(a, body, false)) else {
                                report.skipped += 1;
                                continue;
                            };
                            report.checked_calls += 1;
                            if n != now {
                                report.diagnostics.insert(Diagnostic {
                                    column: None,
                                    file: self.files[caller.file as usize].path.clone(),
                                    line: func.start_position().row as u32 + 1,
                                    kind: "arity",
                                    detail: format!("{} expects {now} positional arguments, found {n}", sym.qualified()),
                                });
                            }
                        }
                    }
                }
            }
            if targets.len() == start {
                targets.push(Target::File(id));
            }
        }
        for (path, oid) in blobs {
            let lang = Lang::from_path(path);
            if (lang.is_some() || path.ends_with(".sql")) && !self.root.join(path).exists() {
                let src = self.blob(oid)?;
                self.lost(path, &crate::parse::extract(path, lang, &src), None, &mut report);
                report.removed.push(path.to_owned());
            }
        }
        rust.review(self, &mut report)?;
        python.review(self, &mut report);
        Ok((targets, report))
    }

    fn blob(&self, oid: &str) -> Result<String, String> {
        let out = command(&self.root).args(["cat-file", "blob", oid]).output().map_err(|e| e.to_string())?;
        if !out.status.success() || out.stdout.len() > 1_000_000 {
            return Err("unavailable or oversized base blob".into());
        }
        String::from_utf8(out.stdout).map_err(|_| "non-UTF-8 base source".into())
    }

    fn lost(&self, path: &str, prior: &crate::parse::FileFacts, current: Option<u32>, report: &mut Verification) {
        for c in prior.contracts.iter().filter(|c| c.defines) {
            if self.files.iter().any(|f| f.contracts.iter().any(|d| d.defines && d.key == c.key)) {
                continue;
            }
            for f in &self.files {
                for r in f.contracts.iter().filter(|r| r.key == c.key && !r.defines) {
                    report.diagnostics.insert(Diagnostic {
                        column: None,
                        file: f.path.clone(),
                        line: r.line,
                        kind: "removed_contract",
                        detail: format!("{} previously defined by {path}", c.key),
                    });
                }
            }
        }
        for s in prior.symbols.iter().filter(|s| s.kind.is_callable() && s.owner.is_none()) {
            if self.by_name.contains_key(&s.name) {
                continue;
            }
            let Some(term) = tokenize(&s.name).into_iter().max_by_key(String::len) else { continue };
            for file in self.bm25.files_with(&term) {
                let f = &self.files[file as usize];
                if f.lang != prior.lang
                    || (current.is_some()
                        && current != Some(file)
                        && !self.file_out[file as usize].iter().any(|&e| Some(self.file_edges[e as usize].to) == current))
                {
                    continue;
                }
                let Ok(src) = self.verified_source(file) else {
                    report.skipped += 1;
                    continue;
                };
                for c in crate::parse::extract(&f.path, f.lang, &src).calls.into_iter().filter(|c| !c.member && c.name == s.name) {
                    report.diagnostics.insert(Diagnostic {
                        column: None,
                        file: f.path.clone(),
                        line: c.line,
                        kind: "possible_removed_reference",
                        detail: format!("{} previously defined by {path}", s.name),
                    });
                }
            }
        }
    }
}
