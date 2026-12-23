//! Optional SCIP references for symbol context. Never infer a call from a reference.
//! A declaration must match the source spelling at its recorded coordinates.
//! Both endpoints are checked against the indexed source on every lookup.
mod store;
#[cfg(test)]
mod tests;
mod wire;
use crate::Index;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fmt::Write;
use std::path::Path;
use store::{Database, Site};

/// One-based line and UTF-8 byte column. The end column is exclusive.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct Location {
    pub file: String,
    pub line: u32,
    pub column: usize,
    pub end_column: usize,
}

/// Direction is from the occurrence to its SCIP definition. Roles are a SCIP bitset.
#[derive(Debug, Serialize)]
pub struct Reference {
    pub at: Location,
    pub roles: i32,
}

#[derive(Debug, Serialize)]
pub struct Dependency {
    pub site: Reference,
    pub definition: Location,
}

#[derive(Debug, Serialize)]
pub struct References {
    pub definition: Location,
    pub incoming: Vec<Reference>,
    pub outgoing: Vec<Dependency>,
}

impl References {
    pub fn render(&self) -> String {
        let mut out = String::from("\n## SCIP references (verified source files)\n");
        for r in &self.incoming {
            let _ = writeln!(out, "- from {}:{}:{}", r.at.file, r.at.line, r.at.column);
        }
        for d in &self.outgoing {
            let to = &d.definition;
            let _ = writeln!(out, "- line {}:{} → {}:{}:{}", d.site.at.line, d.site.at.column, to.file, to.line, to.column);
        }
        out
    }
}

/// Resolve the artifact explicitly selected by the process owner. No automatic
/// discovery from repository contents, no network calls or compiler execution.
pub fn references(index: &Index, symbol: u32, limit: usize) -> Option<References> {
    let path = std::env::var_os("REPOMAP_SCIP")?;
    let db = store::cached(Path::new(&path)).ok()?;
    db.lookup(index, symbol, limit)
}

fn byte_at(line: &str, col: u32, encoding: i32) -> Option<usize> {
    let col = col as usize;
    if encoding == 1 || (encoding == 0 && line.is_ascii()) {
        return line.is_char_boundary(col).then_some(col);
    }
    if !matches!(encoding, 2 | 3) {
        return None;
    }
    let mut units = 0;
    for (pos, ch) in line.char_indices() {
        if units == col {
            return Some(pos);
        }
        units += if encoding == 2 { ch.len_utf16() } else { 1 };
        if units > col {
            return None;
        }
    }
    (units == col).then_some(line.len())
}

impl Database {
    fn lookup(&self, index: &Index, symbol: u32, limit: usize) -> Option<References> {
        let sym = index.symbols.get(symbol as usize)?;
        let file = &index.files[sym.file as usize].path;
        let doc = &self.docs[*self.paths.get(file)?];
        let mut checked = HashMap::new();
        let mut locate = |s: &Site, name: Option<&str>| -> Option<Location> {
            let d = &self.docs[s.doc];
            let text = checked
                .entry(s.doc)
                .or_insert_with(|| {
                    let expected = d.digest?;
                    index.path_ix.get(&d.path)?;
                    let abs = index.root.join(&d.path);
                    if !abs.is_file() || abs.canonicalize().ok()? != abs {
                        return None;
                    }
                    let src = std::fs::read_to_string(abs).ok()?;
                    (Sha256::digest(src.as_bytes())[..] == expected).then_some(src)
                })
                .as_ref()?;
            let line = text.lines().nth((s.line - 1) as usize)?;
            let start = byte_at(line, s.start, d.encoding)?;
            let end = byte_at(line, s.end, d.encoding)?;
            if name.is_some_and(|n| line.get(start..end) != Some(n)) {
                return None;
            }
            Some(Location { file: d.path.clone(), line: s.line, column: start + 1, end_column: end + 1 })
        };
        let sites = &self.sites[doc.sites.clone()];
        // Avoid guessing when two identifiers share the same spelling and line.
        let mut defs =
            sites.iter().filter(|s| s.definition() && s.line == sym.start).filter_map(|s| Some((s, locate(s, Some(&sym.name))?)));
        let (def, definition) = defs.next()?;
        if defs.next().is_some() || self.links[def.id].definition(&self.sites)? != def {
            return None;
        }
        let incoming = self.links[def.id]
            .uses
            .iter()
            .filter_map(|&i| {
                let s = &self.sites[i];
                Some(Reference { at: locate(s, None)?, roles: s.roles })
            })
            .take(limit)
            .collect();
        // Outgoing uses refer to the symbol's source extent, including nested
        // declarations. A line with two unrelated declarations is ambiguous.
        let outgoing = sites
            .iter()
            .filter(|s| !s.definition() && (sym.start..=sym.end).contains(&s.line))
            .filter_map(|s| {
                let target = self.links[s.id].definition(&self.sites)?;
                let at = locate(s, None)?;
                let definition = locate(target, None)?;
                Some(Dependency { site: Reference { at, roles: s.roles }, definition })
            })
            .take(limit)
            .collect();
        Some(References { definition, incoming, outgoing })
    }
}
