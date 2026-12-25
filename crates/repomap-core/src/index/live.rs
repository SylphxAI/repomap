//! A single-repository, file-granularity index for editor queries. Keep a
//! sorted immutable lexical base and splice one replacement into each query
//! list. No persisted cache, source text, per-chunk vectors or syntax trees.
mod links;
mod rank;

use super::{role_of, walk, BuildOptions, Role};
use crate::{lang::Lang, parse, semantic};
use anyhow::{ensure, Context, Result};
use links::{Graph, Links};
use mcp_kit::embed::{self, Vec8};
use rank::Posting;
use serde::Serialize;
use std::fmt::Write;
use std::path::Path;

/// The base is a snapshot. Replace it on disk changes. A buffer affects only
/// its own request and never triggers a repo walk or a disk write.
pub struct LiveIndex {
    waiting_for_model: bool,
    model: Option<semantic::Compact>,
    files: Vec<Document>,
    terms: Vec<Posting>,
    graph: Graph,
}

struct Document {
    path: String,
    role: Role,
    lines: u32,
    links: Links,
    vector: Vec8,
}

impl Document {
    fn parse(id: u32, path: String, src: &str, model: Option<&semantic::Compact>, terms: &mut Vec<Posting>) -> Self {
        let starts = parse::line_starts(src);
        let facts = parse::structure(&path, Lang::from_path(&path), src, &starts);
        let links = Links::extract(&path, src, &facts);
        rank::index(id, &path, src, &facts, terms);
        let vector = model
            .and_then(|m| {
                // Front-load the public vocabulary rather than a license header.
                let mut synopsis = path.clone();
                for s in &facts.symbols {
                    if synopsis.len() >= 1024 {
                        break;
                    }
                    synopsis.push(' ');
                    synopsis.push_str(&s.name);
                }
                synopsis.push('\n');
                synopsis.push_str(&src[..src.floor_char_boundary(4096.min(src.len()))]);
                m.embed(&synopsis)
            })
            .map(|v| embed::quantize(&v))
            .unwrap_or_default();
        let role = role_of(&path, walk::is_test_path(&path));
        Self { path, role, lines: facts.lines, links, vector }
    }
}

/// Direct evidence only. `line` is always in the caller/consumer.
#[derive(Serialize, Debug, PartialEq)]
pub struct Relation {
    pub file: String,
    pub line: u32,
    pub kind: &'static str,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct LiveHit {
    pub file: String,
    pub start: u32,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub impact: Vec<Relation>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub uses: Vec<Relation>,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct LiveResult {
    pub hits: Vec<LiveHit>,
    pub semantic: bool,
}

impl LiveResult {
    pub fn text(&self) -> String {
        let mut out = String::new();
        for hit in &self.hits {
            let _ = writeln!(out, "{}:{}", hit.file, hit.start);
            for e in &hit.impact {
                let _ = writeln!(out, "  <- {}:{} ({})", e.file, e.line, e.kind);
            }
            for e in &hit.uses {
                let _ = writeln!(out, "  -> {} ({} at line {})", e.file, e.kind, e.line);
            }
        }
        out
    }
}

impl LiveIndex {
    pub fn build(root: &Path) -> Result<Self> {
        let root = root.canonicalize()?;
        let (candidates, _) = walk::defer_fixtures(walk::walk(&root)?, &BuildOptions::default());
        let waiting_for_model = semantic::enabled() && !embed::installed(&semantic::SPEC);
        let mut base =
            Self { waiting_for_model, model: semantic::compact(), files: Vec::new(), terms: Vec::new(), graph: Graph::default() };
        for file in candidates {
            let Ok(src) = std::fs::read_to_string(file.abs) else { continue };
            if src.len() as u64 > walk::MAX_FILE_BYTES || src.contains('\0') || walk::looks_generated(&src) {
                continue;
            }
            let id = u32::try_from(base.files.len())?;
            let document = Document::parse(id, file.path, &src, base.model.as_ref(), &mut base.terms);
            base.graph.insert(id, &document.links);
            base.files.push(document);
        }
        base.terms.sort_unstable_by_key(|p| (p.key, p.file));
        Ok(base)
    }

    /// The server may finish fetching weights after the first request. Do
    /// not repeatedly rebuild a lexical base for an unreadable installation.
    pub fn model_arrived(&self) -> bool {
        self.waiting_for_model && self.model.is_none() && embed::installed(&semantic::SPEC)
    }

    /// Use a complete UTF-8 replacement for an existing, indexed path, not
    /// a patch. The relative path is an exact lookup, never opened as a file.
    pub fn query(&mut self, query: &str, limit: usize, buffer: Option<(&str, &str)>) -> Result<LiveResult> {
        ensure!(!query.trim().is_empty() && query.len() <= 65536, "expected 1..=65536 bytes of query text");
        ensure!((1..=100).contains(&limit), "expected limit in 1..=100");
        let Some((path, src)) = buffer else { return Ok(self.rank(query, limit, None, &[])) };
        ensure!(src.len() as u64 <= walk::MAX_FILE_BYTES && !src.contains('\0'), "expected text of at most 1 MB");
        let i = self.files.binary_search_by(|doc| doc.path.as_str().cmp(path)).ok().context("buffer path not indexed")?;
        let mut terms = Vec::new();
        let edit = Document::parse(i as u32, path.to_owned(), src, self.model.as_ref(), &mut terms);
        terms.sort_unstable_by_key(|p| p.key);
        // All fallible operations precede the swap. Both directions of a
        // relation consult the same ownership rows during ranking/rendering.
        let original = self.replace(i, edit);
        let result = self.rank(query, limit, Some(i as u32), &terms);
        self.replace(i, original);
        Ok(result)
    }

    fn replace(&mut self, i: usize, doc: Document) -> Document {
        let old = std::mem::replace(&mut self.files[i], doc);
        self.graph.remove(i as u32, &old.links);
        self.graph.insert(i as u32, &self.files[i].links);
        old
    }
}

#[cfg(test)]
mod tests;
