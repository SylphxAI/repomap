//! Multi-repo workspace graph.
//!
//! `repomap.workspace.toml` lists several repository roots. Each root keeps its
//! own [`Index`] (built by `Index::build`, with its per-file fact cache), and
//! this module joins them through *package identity*: a package one repo
//! publishes (npm `name`, Cargo package or `[lib]` name, Go module path, Python
//! project name) and another repo imports. `impact`, `trace` and `search` then
//! cross repo boundaries.
//!
//! The join never parses anything itself. It reads the raw import specifiers
//! the per-root indexes already hold (`Index::imports_raw`) and the package
//! manifests, so joining an unchanged root costs a manifest scan, and
//! [`WorkspaceGraph::refresh`] rebuilds only the roots whose files changed.
//!
//! Extension point: [`IdentitySource`]. A source says which identities a
//! member publishes and which identities each of its files consumes. The four
//! package ecosystems are built in; proto and OpenAPI contracts are a later
//! source (publish a `proto:<package>` key from the `.proto` file, consume it
//! from the generated-code imports) added through [`JoinOptions::sources`]
//! with no change to the join or the queries.

mod identity;
pub use identity::*;
mod search;
pub use search::*;
mod impact;
pub use impact::*;
mod trace;
pub use trace::*;
mod overview;
pub use overview::*;

use crate::index::{BuildOptions, Index};
use crate::lang::Lang;
use crate::query::{
    ContextOptions, ContextResult, Direction, ImpactOptions, ImpactResult, MapOptions, MapResult,
    SearchHit, SearchOptions, Target, TraceOptions, TraceResult,
};
use anyhow::{bail, Context, Result};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::fmt::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Name of the workspace file.
pub const WORKSPACE_FILE: &str = "repomap.workspace.toml";

type Node = (usize, u32);

/// Cross-repo hops followed by `impact` (repo A to B to C ...).
const MAX_REPO_HOPS: usize = 3;

// ------------------------------------------------------------ config file

/// The roots a `repomap.workspace.toml` lists, resolved against its directory.
///
/// Accepted form (a minimal TOML subset, no dependency on a TOML crate):
/// a top-level `roots = ["../api", "../web"]`, over one or several lines (a
/// `roots` key inside a `[table]` is not read).
pub fn read_workspace_file(file: &Path) -> Result<Vec<PathBuf>> {
    let text =
        std::fs::read_to_string(file).with_context(|| format!("cannot read {}", file.display()))?;
    let base = file.parent().unwrap_or(Path::new("."));
    let mut roots = Vec::new();
    let mut in_roots = false;
    let mut in_table = false;
    for line in text.lines() {
        let line = line.split('#').next().unwrap_or("").trim();
        if !in_roots && line.starts_with('[') {
            in_table = true;
        }
        if in_table {
            continue;
        }
        let rest = if in_roots {
            line
        } else if let Some(r) = line.strip_prefix("roots") {
            let r = r.trim_start();
            let Some(r) = r.strip_prefix('=') else {
                continue;
            };
            in_roots = true;
            r
        } else {
            continue;
        };
        let mut chars = rest.chars();
        while let Some(c) = chars.next() {
            match c {
                '"' | '\'' => {
                    let s: String = chars.by_ref().take_while(|x| *x != c).collect();
                    roots.push(base.join(s));
                }
                ']' => in_roots = false,
                _ => {}
            }
        }
    }
    if roots.is_empty() {
        bail!(
            "{} lists no roots (expected `roots = [\"../a\", \"../b\"]`)",
            file.display()
        );
    }
    Ok(roots)
}

/// The nearest `repomap.workspace.toml` at or above `start`.
pub fn find_workspace_file(start: &Path) -> Option<PathBuf> {
    start
        .ancestors()
        .map(|d| d.join(WORKSPACE_FILE))
        .find(|p| p.is_file())
}

// ----------------------------------------------------------------- graph

/// One repository in the workspace.
pub struct Member {
    /// Short name (the root directory name, made unique).
    pub name: String,
    pub root: PathBuf,
    pub index: Arc<Index>,
}

/// A published identity, owned by a member.
#[derive(Debug, Clone, Serialize)]
pub struct Package {
    pub kind: String,
    pub key: String,
    pub repo: usize,
    pub dir: String,
}

/// A file in one repo importing a package another repo publishes.
#[derive(Debug, Clone, Serialize)]
pub struct CrossEdge {
    pub from_repo: usize,
    pub from_file: u32,
    /// Index into `WorkspaceGraph::packages`.
    pub package: usize,
    /// Path inside the package the import reaches, when it names files there.
    pub sub: Option<String>,
}

#[derive(Default)]
struct Scan {
    published: Vec<Published>,
    consumed: Vec<Consumed>,
}

/// Options for [`join_roots`].
#[derive(Default)]
pub struct JoinOptions {
    /// Skip the on-disk per-file fact cache (the default uses it).
    pub no_cache: bool,
    /// Indexes the caller already holds (the CLI/MCP workspace cache), keyed by
    /// canonical root. A root found here is not built again.
    pub prebuilt: HashMap<PathBuf, Arc<Index>>,
    /// Identity sources beyond the built-in package ecosystems.
    pub sources: Vec<Arc<dyn IdentitySource>>,
}

pub struct WorkspaceGraph {
    pub members: Vec<Member>,
    pub packages: Vec<Package>,
    pub edges: Vec<CrossEdge>,
    sources: Vec<Arc<dyn IdentitySource>>,
    scans: Vec<Scan>,
    by_package: HashMap<usize, Vec<usize>>,
    use_cache: bool,
}

fn build_opts(use_cache: bool) -> BuildOptions {
    BuildOptions {
        use_cache,
        ..Default::default()
    }
}

/// Join the graphs of `roots` into one workspace graph.
///
/// Each root's index comes from `opts.prebuilt` or `Index::build` (so its
/// per-file cache applies); the join itself only reads manifests and the
/// import specifiers those indexes already hold. A single root is valid and
/// yields a graph with no cross-repo edges.
pub fn join_roots(roots: &[PathBuf], opts: &JoinOptions) -> Result<WorkspaceGraph> {
    if roots.is_empty() {
        bail!("workspace has no roots");
    }
    let mut members: Vec<Member> = Vec::new();
    let mut seen: HashSet<PathBuf> = HashSet::new();
    for r in roots {
        let root = r
            .canonicalize()
            .with_context(|| format!("cannot open {}", r.display()))?;
        if !seen.insert(root.clone()) {
            continue;
        }
        let index = match opts.prebuilt.get(&root) {
            Some(i) => i.clone(),
            None => Arc::new(Index::build(&root, &build_opts(!opts.no_cache))?),
        };
        let base = root
            .file_name()
            .map_or("repo".to_string(), |n| n.to_string_lossy().to_string());
        let mut name = base.clone();
        let mut n = 2;
        while members.iter().any(|m| m.name == name) {
            name = format!("{base}-{n}");
            n += 1;
        }
        members.push(Member { name, root, index });
    }
    let mut sources = builtin_sources();
    sources.extend(opts.sources.iter().cloned());
    let mut g = WorkspaceGraph {
        scans: members.iter().map(|_| Scan::default()).collect(),
        members,
        packages: Vec::new(),
        edges: Vec::new(),
        sources,
        by_package: HashMap::new(),
        use_cache: !opts.no_cache,
    };
    for i in 0..g.members.len() {
        g.scans[i] = g.scan(i);
    }
    g.link();
    Ok(g)
}

impl WorkspaceGraph {
    fn scan(&self, repo: usize) -> Scan {
        let m = &self.members[repo];
        let mut s = Scan::default();
        for src in &self.sources {
            s.published.extend(src.published(m));
            // Consumed identities are tagged with the source kind via a prefix.
            for mut c in src.consumed(m) {
                for cand in &mut c.candidates {
                    cand.0 = format!("{}\u{0}{}", src.kind(), cand.0);
                }
                s.consumed.push(c);
            }
        }
        s
    }

    /// Recompute packages and cross-repo edges from the stored scans.
    fn link(&mut self) {
        self.packages.clear();
        self.edges.clear();
        self.by_package.clear();
        let mut ix: HashMap<String, usize> = HashMap::new();
        for (repo, s) in self.scans.iter().enumerate() {
            for p in &s.published {
                let id = format!("{}\u{0}{}", p.kind, p.key);
                // First repo listed wins a duplicate identity.
                ix.entry(id).or_insert_with(|| {
                    self.packages.push(Package {
                        kind: p.kind.clone(),
                        key: p.key.clone(),
                        repo,
                        dir: p.dir.clone(),
                    });
                    self.packages.len() - 1
                });
            }
        }
        let mut seen: HashSet<(usize, u32, usize, Option<String>)> = HashSet::new();
        let mut sub_ok: HashMap<(usize, String), bool> = HashMap::new();
        let mut edges = Vec::new();
        for (repo, s) in self.scans.iter().enumerate() {
            for c in &s.consumed {
                // The first (most specific) candidate that names a foreign package wins.
                for (id, sub) in &c.candidates {
                    let Some(&pkg) = ix.get(id) else { continue };
                    if self.packages[pkg].repo == repo {
                        continue;
                    }
                    let sub = sub.clone().filter(|sub| {
                        *sub_ok
                            .entry((pkg, sub.clone()))
                            .or_insert_with(|| !self.package_files(pkg, Some(sub)).is_empty())
                    });
                    if seen.insert((repo, c.file, pkg, sub.clone())) {
                        edges.push(CrossEdge {
                            from_repo: repo,
                            from_file: c.file,
                            package: pkg,
                            sub,
                        });
                    }
                    break;
                }
            }
        }
        for (i, e) in edges.iter().enumerate() {
            self.by_package.entry(e.package).or_default().push(i);
        }
        self.edges = edges;
    }

    /// Rebuild only the members whose files changed on disk, then re-join.
    /// Returns how many members were re-indexed. An unchanged member costs a
    /// stat walk (`index::fingerprint`), never a parse.
    pub fn refresh(&mut self) -> Result<usize> {
        let mut rebuilt = 0;
        for i in 0..self.members.len() {
            let opts = build_opts(self.use_cache);
            let m = &self.members[i];
            let fresh = crate::index::fingerprint(&m.root, &opts).ok() == Some(m.index.fingerprint)
                && m.index.model_id == crate::semantic::model_id();
            if fresh {
                continue;
            }
            let root = m.root.clone();
            self.members[i].index = Arc::new(Index::build(&root, &opts)?);
            self.scans[i] = self.scan(i);
            rebuilt += 1;
        }
        if rebuilt > 0 {
            self.link();
        }
        Ok(rebuilt)
    }

    /// The member named `name` or rooted at `root`.
    pub fn member(&self, name_or_root: &str) -> Option<usize> {
        let canon = Path::new(name_or_root).canonicalize().ok();
        self.members
            .iter()
            .position(|m| m.name == name_or_root || Some(&m.root) == canon.as_ref())
    }

    /// Files of `pkg` that `sub` names (all code files under the package dir when `None`).
    fn package_files(&self, pkg: usize, sub: Option<&String>) -> Vec<u32> {
        let p = &self.packages[pkg];
        let idx = &self.members[p.repo].index;
        let prefix = if p.dir.is_empty() {
            String::new()
        } else {
            format!("{}/", p.dir)
        };
        idx.code_files()
            .filter(|(_, f)| {
                f.path
                    .strip_prefix(&prefix)
                    .is_some_and(|rel| sub.is_none_or(|s| sub_matches(rel, s)))
            })
            .map(|(i, _)| i)
            .collect()
    }

    /// Cross-repo files that import something living in `repo:file`.
    pub fn importers_of(&self, repo: usize, file: u32) -> Vec<&CrossEdge> {
        let path = &self.members[repo].index.files[file as usize].path;
        let mut deepest: HashMap<&str, usize> = HashMap::new();
        for (i, p) in self.packages.iter().enumerate() {
            let inside =
                p.repo == repo && (p.dir.is_empty() || path.starts_with(&format!("{}/", p.dir)));
            if inside
                && deepest
                    .get(p.kind.as_str())
                    .is_none_or(|&j| self.packages[j].dir.len() < p.dir.len())
            {
                deepest.insert(p.kind.as_str(), i);
            }
        }
        let mut out = Vec::new();
        for pkg in deepest.values() {
            let dir = &self.packages[*pkg].dir;
            let rel = path.strip_prefix(&format!("{dir}/")).unwrap_or(path);
            for &e in self.by_package.get(pkg).into_iter().flatten() {
                let e = &self.edges[e];
                if e.sub.as_ref().is_none_or(|s| sub_matches(rel, s)) {
                    out.push(e);
                }
            }
        }
        out
    }

    fn label(&self, repo: usize, file: u32) -> String {
        format!(
            "{}:{}",
            self.members[repo].name, self.members[repo].index.files[file as usize].path
        )
    }

    /// Split an optional `repo:` prefix from a target; unprefixed targets
    /// resolve in the first member (the home repo) that knows them.
    fn locate(&self, q: &str) -> Result<(usize, String), String> {
        if let Some((p, rest)) = q.split_once(':') {
            if let Some(i) = self.members.iter().position(|m| m.name == p) {
                if !rest.is_empty() {
                    return self.members[i]
                        .index
                        .resolve(rest)
                        .map(|_| (i, rest.to_string()));
                }
            }
        }
        let mut first_err = None;
        for (i, m) in self.members.iter().enumerate() {
            match m.index.resolve(q) {
                Ok(_) => return Ok((i, q.to_string())),
                Err(e) => first_err = first_err.or(Some(e)),
            }
        }
        Err(first_err.unwrap_or_else(|| "empty workspace".into()))
    }

    fn file_of(&self, repo: usize, q: &str) -> Option<u32> {
        let idx = &self.members[repo].index;
        match idx.resolve(q).ok()?.0 {
            Target::File(f) => Some(f),
            Target::Symbol(s) => Some(idx.symbols[s as usize].file),
        }
    }
}

/// `rel` (a file path inside a package) is the file or directory `sub` names.
fn sub_matches(rel: &str, sub: &str) -> bool {
    let sub = sub.trim_matches('/');
    let stem = rel.rsplit_once('.').map_or(rel, |(s, _)| s);
    stem == sub || rel.starts_with(&format!("{sub}/")) || stem.starts_with(&format!("{sub}/"))
}

