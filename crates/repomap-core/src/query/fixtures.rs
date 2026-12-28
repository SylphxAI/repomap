//! Resolve pytest requests from the collecting test's perspective. Fixture
//! lifetime (function/session/etc.) does not change definition visibility.
#![forbid(unsafe_code)]
mod discovery;
mod syntax;
use super::*;
use crate::kernels::{fixture_argument, fixture_binding};
use crate::lang::Lang;
use rayon::prelude::*;
use std::path::Path;
use tree_sitter::Tree;

#[derive(Default)]
struct Requests {
    need: Vec<String>,
    direct: Vec<String>,
}
impl Requests {
    fn extend(&mut self, other: Self) {
        self.need.extend(other.need);
        self.direct.extend(other.direct);
    }
}
struct Fixture {
    span: std::ops::Range<usize>,
    deps: Vec<String>,
    changed: bool,
}
#[derive(Default)]
struct Scope {
    marks: Requests,
    defs: HashMap<String, Fixture>,
    tests: Vec<Requests>,
    classes: Vec<Scope>,
    disabled: bool,
}

fn reaches(scopes: &[&Scope], test: &Requests) -> bool {
    let roots = || scopes.iter().map(|s| &s.marks).chain([test]);
    let mut pending: Vec<_> = roots().flat_map(|r| r.need.iter().map(|n| (n, usize::MAX, false))).collect();
    let mut visited = HashSet::new();
    while let Some((name, caller, same)) = pending.pop() {
        let direct = roots().any(|r| r.direct.contains(name));
        for (i, s) in scopes.iter().enumerate().rev() {
            let Some(f) = s.defs.get(name) else { continue };
            match fixture_binding(direct.into(), same.into(), i as u64, caller as u64, f.changed.into()) {
                0 => break,
                1 => continue,
                2 => {
                    if visited.insert((i, name)) {
                        pending.extend(f.deps.iter().map(|d| (d, i, d == name)));
                    }
                    break;
                }
                _ => return true,
            }
        }
    }
    false
}
impl Scope {
    fn affected<'a>(&'a self, chain: &mut Vec<&'a Scope>) -> bool {
        if self.disabled {
            return false;
        }
        chain.push(self);
        let hit = self.tests.iter().any(|test| reaches(chain, test)) || self.classes.iter().any(|class| class.affected(chain));
        chain.pop();
        hit
    }
}

fn parse(src: &str) -> Result<Scope, String> {
    let t = verify::tree(Lang::Python, src).ok_or("Python parser unavailable")?;
    Ok(syntax::module(&t, src))
}

#[derive(Default)]
pub(super) struct Changes {
    pub(super) files_changed: usize,
    pure: usize,
    edited: HashMap<String, Scope>,
}
impl Changes {
    pub(super) fn compare(&mut self, path: &str, t: &Tree, src: &str, old: Option<&Tree>, prior: &str) {
        if !Path::new(path).ends_with("conftest.py") {
            return;
        }
        let mut current = syntax::module(t, src);
        let before = old.map(|t| syntax::module(t, prior)).unwrap_or_default();
        for (name, f) in &mut current.defs {
            f.changed = before.defs.get(name).is_none_or(|p| src.get(f.span.clone()) != prior.get(p.span.clone()));
        }
        if current.defs.values().any(|f| f.changed) {
            if outside(&current, src) == outside(&before, prior) {
                self.pure += 1;
            }
            self.edited.insert(path.to_owned(), current);
        }
    }
    pub(super) fn any(&self) -> bool {
        !self.edited.is_empty()
    }
    pub(super) fn only(&self) -> bool {
        self.pure > 0 && self.files_changed == self.pure
    }
    pub(super) fn tests(
        mut self,
        root: &Path,
        paths: &[&str],
        read: impl Fn(&str) -> Result<String, String> + Sync,
    ) -> Result<Vec<String>, String> {
        if !self.any() {
            return Ok(vec![]);
        }
        let discovery = discovery::Discovery::read(root);
        let dirs: Vec<_> = self.edited.keys().filter_map(|p| Path::new(p).parent().map(Path::to_owned)).collect();
        for &path in paths {
            if Path::new(path).ends_with("conftest.py") && !self.edited.contains_key(path) {
                self.edited.insert(path.to_owned(), parse(&read(path)?)?);
            }
        }
        let mut tests: Vec<String> = paths
            .par_iter()
            .filter_map(|&file| {
                let path = Path::new(file);
                let name = path.file_name()?.to_str()?;
                if !discovery.candidate(path, name) || !dirs.iter().any(|d| path.starts_with(d)) {
                    return None;
                }
                let mut chain: Vec<_> =
                    path.ancestors().skip(1).filter_map(|dir| self.edited.get(dir.join("conftest.py").to_str()?)).collect();
                chain.reverse();
                match read(file).and_then(|src| parse(&src)) {
                    Ok(mut module) => {
                        module.marks.need.extend_from_slice(&discovery.implicit);
                        module.affected(&mut chain).then(|| Ok(file.to_owned()))
                    }
                    Err(e) => Some(Err(e)),
                }
            })
            .collect::<Result<_, String>>()?;
        tests.sort();
        Ok(tests)
    }
}

// Only skip the ordinary import graph if every other byte is unchanged.
fn outside<'a>(scope: &Scope, src: &'a str) -> Vec<&'a str> {
    let mut spans: Vec<_> = scope.defs.values().map(|f| f.span.clone()).collect();
    spans.sort_by_key(|s| s.start);
    let mut end = 0;
    let mut parts = Vec::new();
    for span in spans {
        parts.push(&src[end..span.start]);
        end = span.end;
    }
    parts.push(&src[end..]);
    parts
}

fn source(root: &Path, path: &str) -> Result<String, String> {
    use std::io::Read;
    let file = root.join(path);
    if file.canonicalize().ok().as_ref() != Some(&file) || !file.is_file() {
        return Err("source path changed".into());
    }
    let mut src = String::new();
    std::fs::File::open(file).and_then(|f| f.take(1_000_001).read_to_string(&mut src)).map_err(|e| e.to_string())?;
    if src.len() > 1_000_000 {
        return Err("oversized source".into());
    }
    Ok(src)
}

pub(super) fn select(root: &Path, tree: &[u8]) -> Option<Vec<String>> {
    if std::env::var_os("REPOMAP_BASE").is_some() {
        return None;
    }
    let blobs = verify::blobs(tree).ok()?;
    if !blobs.keys().any(|p| Path::new(p).ends_with("conftest.py")) {
        return None;
    }
    let paths = crate::index::selection_paths(root).ok()?;
    let mut changes = Changes::default();
    for path in paths.iter().filter(|p| Path::new(p).ends_with("conftest.py")) {
        let src = source(root, path).ok()?;
        let oid = *blobs.get(path.as_str())?;
        if crate::parse::git_blob(&src) == oid {
            continue;
        }
        let prior = verify::blob(root, oid).ok()?;
        changes.files_changed += 1;
        changes.compare(path, &verify::tree(Lang::Python, &src)?, &src, verify::tree(Lang::Python, &prior).as_ref(), &prior);
    }
    if !changes.only() {
        return None;
    }
    if blobs.keys().any(|p| (Lang::from_path(p).is_some() || p.ends_with(".sql")) && !root.join(p).exists()) {
        return None;
    }
    paths.par_iter().filter(|p| !Path::new(p).ends_with("conftest.py")).try_for_each(|p| {
        let oid = blobs.get(p.as_str())?;
        (crate::parse::git_blob(&source(root, p).ok()?) == *oid).then_some(())
    })?;
    changes.tests(root, &paths.iter().map(String::as_str).collect::<Vec<_>>(), |p| source(root, p)).ok()
}
