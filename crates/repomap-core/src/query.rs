//! The five questions agents ask: map, search, context, trace, impact.
//! Each returns a serializable result with a compact text rendering that
//! cites `file:line`.

mod map;
pub use map::*;
mod search;
pub use search::*;
mod context;
pub use context::*;
mod trace;
pub use trace::*;
mod impact;
pub use impact::*;

use crate::graph::parent_dir;
use crate::index::{EdgeKind, Index};
use crate::tokenize::tokenize;
use serde::Serialize;
use std::collections::{HashMap, HashSet, VecDeque};
use std::fmt::Write;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Target {
    File(u32),
    Symbol(u32),
}

#[derive(Debug, Clone, Serialize)]
pub struct SymRef {
    pub name: String,
    pub kind: &'static str,
    pub file: String,
    pub line: u32,
    pub end: u32,
}

#[derive(Debug, Clone, Serialize)]
pub struct Site {
    pub symbol: SymRef,
    /// Call-site line (in the caller's file for callers, in this symbol for callees).
    pub at: u32,
    pub via: &'static str,
}

impl Index {
    fn symbols_of(&self, t: Target) -> Vec<u32> {
        match t {
            Target::Symbol(s) => vec![s],
            Target::File(f) => self.file_symbols(f).map(|s| s as u32).collect(),
        }
    }

    fn file_of(&self, t: Target) -> u32 {
        match t {
            Target::File(f) => f,
            Target::Symbol(s) => self.symbols[s as usize].file,
        }
    }


    pub fn sym_ref(&self, s: u32) -> SymRef {
        let sym = &self.symbols[s as usize];
        SymRef {
            name: sym.qualified(),
            kind: sym.kind.as_str(),
            file: self.files[sym.file as usize].path.clone(),
            line: sym.start,
            end: sym.end,
        }
    }

    fn community_name(&self, file: u32) -> &str {
        match self.community.get(file as usize) {
            Some(&c) if (c as usize) < self.communities.len() => &self.communities[c as usize].name,
            _ => "-",
        }
    }

    /// Resolve `path`, `path:line`, `Owner.name`, `Owner::name` or `name`.
    pub fn resolve(&self, q: &str) -> Result<(Target, Vec<Target>), String> {
        let q = q.trim().trim_start_matches("./");
        if q.is_empty() {
            return Err("empty target".into());
        }
        if let Some((p, line)) = q.rsplit_once(':') {
            if let Ok(line) = line.parse::<u32>() {
                if let Some(f) = self.find_file(p) {
                    return Ok((self.symbol_at(f, line).map_or(Target::File(f), Target::Symbol), vec![]));
                }
            }
        }
        if let Some(f) = self.find_file(q) {
            return Ok((Target::File(f), vec![]));
        }
        let parts: Vec<&str> = q.split(['.', '#', ':']).filter(|s| !s.is_empty()).collect();
        let (owner, name) = if parts.len() >= 2 {
            (Some(parts[parts.len() - 2]), parts[parts.len() - 1])
        } else {
            (None, q)
        };
        let mut cands: Vec<u32> = self.by_name.get(name).cloned().unwrap_or_default();
        if let Some(o) = owner {
            let owned: Vec<u32> = cands
                .iter()
                .copied()
                .filter(|s| self.symbols[*s as usize].owner.as_deref() == Some(o))
                .collect();
            if !owned.is_empty() {
                cands = owned;
            }
        }
        if cands.is_empty() {
            let lname = name.to_ascii_lowercase();
            cands = self
                .symbols
                .iter()
                .enumerate()
                .filter(|(_, s)| s.name.to_ascii_lowercase() == lname)
                .map(|(i, _)| i as u32)
                .collect();
        }
        if cands.is_empty() {
            return Err(format!("no file or symbol matches `{q}`. Try `search` first.{}", self.not_analysed_note()));
        }
        cands.sort_by(|a, b| {
            let fa = self.files[self.symbols[*a as usize].file as usize].is_test;
            let fb = self.files[self.symbols[*b as usize].file as usize].is_test;
            fa.cmp(&fb).then(self.sym_rank[*b as usize].partial_cmp(&self.sym_rank[*a as usize]).unwrap_or(std::cmp::Ordering::Equal))
        });
        let best = Target::Symbol(cands[0]);
        let alts = cands[1..].iter().take(5).map(|s| Target::Symbol(*s)).collect();
        Ok((best, alts))
    }

    pub fn find_file(&self, p: &str) -> Option<u32> {
        let p = p.trim_start_matches("./").replace('\\', "/");
        if let Some(&f) = self.path_ix.get(&p) {
            return Some(f);
        }
        let abs_root = self.root.to_string_lossy().replace('\\', "/");
        if let Some(rel) = p.strip_prefix(&format!("{abs_root}/")) {
            if let Some(&f) = self.path_ix.get(rel) {
                return Some(f);
            }
        }
        if !p.contains('.') && !p.contains('/') {
            return None;
        }
        let suffix = format!("/{p}");
        let mut found = self.files.iter().enumerate().filter(|(_, f)| f.path.ends_with(&suffix));
        let first = found.next();
        if found.next().is_none() {
            return first.map(|(i, _)| i as u32);
        }
        None
    }

    fn target_label(&self, t: Target) -> String {
        match t {
            Target::File(f) => self.files[f as usize].path.clone(),
            Target::Symbol(s) => {
                let r = self.sym_ref(s);
                format!("{} {} ({}:{})", r.kind, r.name, r.file, r.line)
            }
        }
    }
}

fn deferred_tail(files: usize, dirs: &[String]) -> String {
    if files == 0 {
        return String::new();
    }
    format!("\nNot analysed: {files} fixture files in {} (target the dir or pass --include-fixtures).\n", dirs.join(", "))
}

fn plural(n: usize, word: &str) -> String {
    if n == 1 { format!("1 {word}") } else { format!("{n} {word}s") }
}

fn truncate(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        s.to_string()
    } else {
        let mut t: String = s.chars().take(n).collect();
        t.push('…');
        t
    }
}

fn number(code: &str, start: u32) -> String {
    code.lines()
        .enumerate()
        .map(|(i, l)| format!("{:>5}| {}", start + i as u32, l))
        .collect::<Vec<_>>()
        .join("\n")
}

