//! Opt-in, immutable reverse graph. No text index, embedding, snapshot writes,
//! subprocesses, or quadratic transitive-closure matrix. A batch sees one tree.
use crate::lang::Lang;
use crate::parse::{FileFacts, Kind};
use anyhow::{ensure, Context, Result};
use rayon::prelude::*;
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::path::Path;

mod declarative;
mod extra;
mod link;

struct Unit {
    path: String,
    family: &'static str,
    facts: FileFacts,
    base: usize,
    impls: Vec<(String, String)>,
}

fn read(root: &Path, path: String) -> Result<Option<Unit>> {
    let data = std::fs::read(root.join(&path)).with_context(|| format!("reading {path}"))?;
    let Ok(src) = std::str::from_utf8(&data) else { return Ok(None) };
    let mut impls = Vec::new();
    let (family, facts) = if let Some(lang) = Lang::from_path(&path) {
        let family = match lang {
            Lang::JavaScript | Lang::TypeScript | Lang::Tsx => "js",
            Lang::C | Lang::Cpp => "c",
            Lang::Python => "python",
            Lang::Rust => "rust",
            Lang::Go => "go",
            Lang::Java => "java",
            Lang::CSharp => "c#",
            Lang::Swift => "swift",
            Lang::Kotlin => "kotlin",
            Lang::Ruby => "ruby",
            Lang::Php => "php",
        };
        (family, crate::parse::oracle_facts(lang, src, &mut impls))
    } else if let Some(pair) = extra::parse(&path, src).or_else(|| declarative::parse(&path, src)) {
        pair
    } else {
        return Ok(None);
    };
    Ok(Some(Unit { path, facts, family, base: 0, impls }))
}

/// Stable wire identities are relative path, definition start line, simple name.
#[derive(Serialize)]
pub struct Answer<'a> {
    pub target: &'a str,
    pub files: usize,
    pub callers: Vec<&'a str>,
    pub implementors: Vec<&'a str>,
    pub tests: Vec<&'a str>,
}

#[derive(Serialize)]
pub struct Site<'a> {
    pub path: &'a str,
    pub line: u32,
}

#[derive(Serialize)]
pub struct SiteAnswer<'a> {
    pub target: &'a str,
    pub files: usize,
    pub sites: Vec<Site<'a>>,
}

// Only requested for site queries. File indices follow sorted relative paths.
type Sites = HashMap<usize, Vec<(usize, u32)>>;

pub struct Oracle {
    paths: Vec<String>,
    ids: Vec<String>,
    lookup: Vec<usize>,
    incoming: Vec<Vec<usize>>,
    sites: Option<Sites>,
    implementors: Vec<Vec<usize>>,
    test: Vec<Option<usize>>,
    enclosing: HashMap<usize, usize>,
}

impl Oracle {
    pub fn build(root: &Path) -> Result<Self> {
        Self::scan(root, None)
    }

    /// Keep reference lines for `query_sites` in addition to the reverse graph.
    pub fn with_sites(root: &Path) -> Result<Self> {
        Self::scan(root, Some(Sites::new()))
    }

    fn scan(root: &Path, mut sites: Option<Sites>) -> Result<Self> {
        ensure!(root.is_dir(), "expected a directory");
        let walker = ignore::WalkBuilder::new(root)
            .git_global(false)
            .parents(false)
            .require_git(false)
            .max_filesize(Some(4 << 20))
            .filter_entry(|e| {
                e.depth() == 0 || !matches!(e.file_name().to_str(), Some("target" | "build" | "node_modules" | "dist" | "vendor"))
            })
            .build();
        let mut paths = Vec::new();
        for entry in walker {
            let entry = entry?;
            if !entry.file_type().is_some_and(|t| t.is_file()) {
                continue;
            }
            let path = entry.path().strip_prefix(root)?.to_str().context("non-UTF8 path")?.replace(std::path::MAIN_SEPARATOR, "/");
            if Lang::from_path(&path).is_some() || extra::supports(&path) || declarative::supports(&path) {
                paths.push(path);
            }
        }
        paths.sort_unstable();
        let parsed = paths.into_par_iter().map(|p| read(root, p)).collect::<Result<Vec<_>>>()?;
        let mut units: Vec<_> = parsed.into_iter().flatten().collect();
        let mut ids = Vec::new();
        let mut test = Vec::new();
        let mut enclosing = HashMap::new();
        for (i, u) in units.iter_mut().enumerate() {
            u.base = ids.len();
            let path = &u.path;
            let basename = path.rsplit('/').next().unwrap_or(path);
            let suite =
                (crate::index::is_test_path(path) || matches!(basename, "test.ts" | "test.js" | "test.tsx" | "test.py")).then_some(i);
            for s in &u.facts.symbols {
                if let Some(p) = s.parent.filter(|p| u.facts.symbols[*p as usize].kind.is_callable()) {
                    enclosing.insert(ids.len(), u.base + p as usize);
                }
                ids.push(format!("{path}:{}#{}", s.start, s.name));
                test.push(suite);
            }
            ids.push(format!("{path}:1#<module>"));
            test.push(suite);
        }
        let mut incoming = vec![vec![]; ids.len()];
        let mut implementors = vec![vec![]; ids.len()];
        link::link(&units, &mut incoming, &mut implementors, sites.as_mut());
        if let Some(rows) = &mut sites {
            for row in rows.values_mut() {
                row.sort_unstable();
                row.dedup();
            }
        }
        let paths = units.into_iter().map(|u| u.path).collect();
        let mut lookup: Vec<_> = (0..ids.len()).collect();
        lookup.sort_unstable_by_key(|&i| &ids[i]);
        for row in incoming.iter_mut().chain(&mut implementors) {
            row.sort_unstable_by_key(|&i| &ids[i]);
            row.dedup();
        }
        Ok(Self { paths, ids, lookup, incoming, sites, implementors, test, enclosing })
    }

    pub fn files(&self) -> usize {
        self.paths.len()
    }

    fn resolve(&self, target: &str) -> Result<usize> {
        let pos = self.lookup.partition_point(|&i| self.ids[i].as_str() < target);
        let &id = self.lookup.get(pos).filter(|&&i| self.ids[i] == target).context("unknown target; expected path:line#name")?;
        ensure!(!self.lookup.get(pos + 1).is_some_and(|&i| self.ids[i] == target), "ambiguous target");
        Ok(id)
    }

    /// Direct reference lines only. No expansion through callers or implementors.
    pub fn query_sites(&self, target: &str) -> Result<SiteAnswer<'_>> {
        let rows = self.sites.as_ref().context("site queries require Oracle::with_sites")?;
        let id = self.resolve(target)?;
        let sites = rows.get(&id).into_iter().flatten().map(|&(i, line)| Site { path: &self.paths[i], line }).collect();
        Ok(SiteAnswer { target: &self.ids[id], files: self.files(), sites })
    }

    pub fn query(&self, target: &str) -> Result<Answer<'_>> {
        let id = self.resolve(target)?;
        let labels = |row: &[usize]| {
            let mut names: Vec<_> = row.iter().map(|&i| self.ids[i].as_str()).collect();
            names.dedup();
            names
        };
        let mut seen = HashSet::new();
        let mut pending = vec![id];
        let mut tests = Vec::new();
        while let Some(node) = pending.pop() {
            if !seen.insert(node) {
                continue;
            }
            if let Some(file) = self.test[node] {
                tests.push(self.paths[file].as_str())
            }
            pending.extend(&self.incoming[node]);
            pending.extend(self.enclosing.get(&node));
        }
        tests.sort_unstable();
        tests.dedup();
        Ok(Answer {
            target: &self.ids[id],
            files: self.files(),
            callers: labels(&self.incoming[id]),
            implementors: labels(&self.implementors[id]),
            tests,
        })
    }
}
