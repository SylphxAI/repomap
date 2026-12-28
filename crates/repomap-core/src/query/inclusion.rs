//! Join literal arguments to checkout inputs, not to indexed language names.
//! No project execution, text conversion, external diffs or asset previews.
#![forbid(unsafe_code)]

use super::Index;
use crate::parse::inclusion::Literal;
use serde::Serialize;
use sha1::{Digest, Sha1};
use std::collections::{BTreeMap, HashMap};
use std::fs::File;
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};

#[derive(Debug, Serialize, Eq, PartialEq, Ord, PartialOrd)]
pub struct RustInclusion {
    pub input: String,
    pub file: String,
    pub line: usize,
    pub kind: String,
}

fn resolve(file: &str, literal: &str) -> Option<String> {
    if literal.is_empty() || literal.contains('\0') || Path::new(literal).has_root() {
        return None;
    }
    let mut path = PathBuf::new();
    for component in Path::new(file).parent()?.components().chain(Path::new(literal).components()) {
        match component {
            Component::Normal(name) if !name.eq_ignore_ascii_case(".git") => path.push(name),
            Component::ParentDir if path.pop() => (),
            Component::CurDir => (),
            _ => return None,
        }
    }
    let s = path.to_str()?;
    if s.is_empty() {
        return None;
    }
    Some(s.replace(std::path::MAIN_SEPARATOR, "/"))
}

#[cfg(unix)]
fn open(root: &Path, path: &str) -> io::Result<File> {
    use rustix::fs::{openat, Mode, OFlags};
    let mut dir = File::open(root)?;
    let mut parts = path.split('/').peekable();
    while let Some(part) = parts.next() {
        let mut flags = OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK;
        if parts.peek().is_some() {
            flags |= OFlags::DIRECTORY;
        }
        dir = openat(dir, part, flags, Mode::empty())?.into();
    }
    Ok(dir)
}

#[cfg(not(unix))]
fn open(root: &Path, path: &str) -> io::Result<File> {
    let mut full = root.to_owned();
    for part in path.split('/') {
        full.push(part);
        if full.symlink_metadata()?.is_symlink() || !full.canonicalize()?.starts_with(root) {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
    }
    File::open(full)
}

impl Index {
    fn input_changed(&self, path: &str, old: Option<&&str>) -> io::Result<bool> {
        if let Some(&id) = self.path_ix.get(path) {
            return Ok(old.copied() != Some(self.files[id as usize].blob.as_str()));
        }
        let mut file = match open(&self.root, path) {
            Ok(file) => file,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(old.is_some()),
            // Symlinks and other non-checkout inputs are outside this review.
            Err(_) => return Ok(false),
        };
        let meta = file.metadata()?;
        if !meta.is_file() {
            return Ok(false);
        }
        let Some(old) = old else {
            return Ok(true);
        };
        let mut blob = Sha1::new();
        blob.update(format!("blob {}\0", meta.len()));
        let mut buf = [0; 32768];
        loop {
            let n = file.read(&mut buf)?;
            if n == 0 {
                break;
            }
            blob.update(&buf[..n]);
        }
        let hash = blob.finalize().iter().map(|b| format!("{b:02x}")).collect::<String>();
        Ok(hash != **old)
    }

    pub(super) fn changed_inclusions(&self, blobs: &BTreeMap<&str, &str>) -> Result<Vec<RustInclusion>, String> {
        let mut hits = Vec::new();
        let mut inputs = HashMap::new();
        let mut visit = |file: &str, literal: &Literal| -> Result<(), String> {
            let Some(input) = resolve(file, &literal.path) else { return Ok(()) };
            let changed = inputs.entry(input.clone()).or_insert_with(|| self.input_changed(&input, blobs.get(input.as_str())));
            if *changed.as_ref().map_err(|_| "cannot compare Rust input")? {
                hits.push(RustInclusion { input, file: file.to_owned(), line: literal.line, kind: literal.kind.clone() });
            }
            Ok(())
        };
        for f in &self.files {
            for literal in &f.inclusions {
                visit(&f.path, literal)?;
            }
        }
        // Tracked owners can be outside the symbol graph (e.g. deferred fixtures).
        // Read only regular local Rust sources and reuse the same token matcher.
        for &path in blobs.keys() {
            if !path.ends_with(".rs") || self.path_ix.contains_key(path) {
                continue;
            }
            if resolve("owner.rs", path).as_deref() != Some(path) {
                continue;
            }
            let Ok(mut file) = open(&self.root, path) else { continue };
            if !file.metadata().is_ok_and(|m| m.is_file()) {
                continue;
            }
            let mut src = String::new();
            if file.read_to_string(&mut src).is_err() || !src.contains("include") {
                continue;
            }
            if let Some(tree) = super::verify::tree(crate::lang::Lang::Rust, &src) {
                for literal in crate::parse::inclusion::collect(tree.root_node(), &src) {
                    visit(path, &literal)?;
                }
            }
        }
        hits.sort_unstable();
        hits.dedup();
        Ok(hits)
    }
}
