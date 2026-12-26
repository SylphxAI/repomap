//! A revision-bound source identity shared by retrieval, seen state and edits.
use crate::{lang::Lang, parse, Index};
use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::Path;

pub(crate) fn digest(source: &str) -> [u8; 32] {
    Sha256::digest(source.as_bytes()).into()
}

pub fn revision(source: &str) -> String {
    format!("{:x}", Sha256::digest(source.as_bytes()))
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(deny_unknown_fields)]
pub struct Anchor {
    pub path: String,
    pub name: String,
    pub kind: String,
    pub start: u32,
    pub end: u32,
    pub bytes: std::ops::Range<usize>,
    pub sha256: String,
}

impl Index {
    pub fn anchor(&self, id: u32) -> Option<Anchor> {
        let s = self.symbols.get(id as usize)?;
        let file = &self.files[s.file as usize];
        // Kotlin parser input may contain inserted semicolons.
        if file.lang == Some(Lang::Kotlin) {
            return None;
        }
        Some(Anchor {
            path: file.path.clone(),
            name: s.qualified(),
            kind: s.kind.as_str().into(),
            start: s.start,
            end: s.end,
            bytes: s.bytes.clone(),
            sha256: file.digest.iter().map(|b| format!("{b:02x}")).collect(),
        })
    }

    pub fn verified_source(&self, file: u32) -> Result<String> {
        let f = self.files.get(file as usize).context("invalid file")?;
        let p = self.root.join(&f.path);
        ensure!(p.canonicalize()? == p && p.is_file(), "source path changed");
        let source = std::fs::read_to_string(p)?;
        ensure!(digest(&source) == f.digest, "source changed since indexing, refresh the index");
        Ok(source)
    }
}

impl Anchor {
    /// Plan the full new source without touching the filesystem. Reject ambiguous
    /// captures, adjacent definitions smuggled into the replacement and syntax errors.
    pub fn replace(&self, source: &str, replacement: &str) -> Result<String> {
        ensure!(source.len() <= 1_000_000 && revision(source) == self.sha256, "stale source digest");
        let path = Path::new(&self.path);
        ensure!(
            !path.is_absolute()
                && !self.path.contains(['\\', ':', '\0'])
                && self.path.split('/').all(|s| !s.is_empty() && !s.starts_with('.')),
            "invalid source path"
        );
        let lang = Lang::from_path(&self.path).context("unsupported language")?;
        ensure!(lang != Lang::Kotlin, "Kotlin byte offsets unavailable");
        let matches = |text: &str, end: usize, original: bool| {
            let f = parse::extract(&self.path, Some(lang), text);
            f.valid_syntax
                && f.symbols
                    .iter()
                    .filter(|s| {
                        let name = s.owner.as_ref().map_or_else(|| s.name.clone(), |o| format!("{o}.{}", s.name));
                        s.bytes == (self.bytes.start..end)
                            && s.kind.as_str() == self.kind
                            && name == self.name
                            && (!original || (s.start == self.start && s.end == self.end))
                    })
                    .count()
                    == 1
        };
        ensure!(
            crate::policy_kernels::valid_byte_range(self.bytes.start, self.bytes.end, source.len())
                && source.get(self.bytes.clone()).is_some()
                && matches(source, self.bytes.end, true),
            "symbol identity or syntax mismatch"
        );
        ensure!(crate::policy_kernels::valid_replacement(replacement.len(), replacement.contains('\0')), "invalid replacement");
        let mut updated = source.to_string();
        updated.replace_range(self.bytes.clone(), replacement);
        ensure!(
            updated.len() <= 1_000_000 && matches(&updated, self.bytes.start + replacement.len(), false),
            "replacement must be one complete valid definition with the same identity"
        );
        Ok(updated)
    }
}
