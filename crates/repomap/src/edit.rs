//! Explicit single-definition edits. Never registered with any server.
#[path = "cli_policy/mod.rs"]
pub(crate) mod cli_policy;
use anyhow::{ensure, Context, Result};
use repomap_core::surgery::{revision, Anchor};
use std::io::Read;
#[cfg(unix)]
use std::io::Write;
use std::path::Path;

pub fn run(args: &super::Args) -> Result<()> {
    ensure!(
        args.positional.is_empty() && args.flags.keys().all(|k| matches!(k.as_str(), "root" | "C" | "apply" | "json")),
        "usage: repomap edit [-C ROOT] [--apply] < request.json"
    );
    let mut input = Vec::new();
    std::io::stdin().take(6_100_001).read_to_end(&mut input)?;
    ensure!(cli_policy::rmp_edit_size_ok(input.len() as u64) != 0, "edit too large");
    let request: serde_json::Value = serde_json::from_slice(&input)?;
    let a: Anchor = serde_json::from_value(request["anchor"].clone())?;
    let replacement = request["replacement"].as_str().context("missing replacement")?;
    let root = args.root().canonicalize()?;
    let idx = super::Index::build(&root, &super::BuildOptions::default())?;
    let file = *idx.path_ix.get(&a.path).context("not an indexed source file")?;
    ensure!(idx.file_symbols(file).any(|i| idx.anchor(i as u32).as_ref() == Some(&a)), "stale or unknown anchor");
    let source = idx.verified_source(file)?;
    let next = a.replace(&source, replacement)?;
    let changed = source != next;
    let apply = changed && args.flag("apply") == Some("true");
    if apply {
        commit(&root, &a, &source, &next)?;
    }
    println!("{}", serde_json::json!({"path":a.path,"applied":apply,"changed":changed,"before":a.sha256,"after":revision(&next)}));
    Ok(())
}

#[cfg(unix)]
fn commit(root: &Path, a: &Anchor, source: &str, next: &str) -> Result<()> {
    use rustix::fs::{open, openat, renameat, unlinkat, AtFlags, Mode, OFlags};
    use std::fs::File;
    use std::os::unix::fs::MetadataExt;
    let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK;
    let dir_flags = flags | OFlags::DIRECTORY;
    let mut dir = open(root, dir_flags, Mode::empty())?;
    let mut parts = a.path.split('/');
    let name = parts.next_back().context("missing name")?;
    for part in parts {
        dir = openat(&dir, part, dir_flags, Mode::empty())?;
    }
    let read = || -> Result<File> { Ok(openat(&dir, name, flags, Mode::empty())?.into()) };
    let original = read()?;
    original.try_lock()?;
    let meta = original.metadata()?;
    ensure!(cli_policy::rmp_edit_meta_safe(u64::from(meta.is_file()), meta.nlink(), u64::from(meta.mode())) != 0, "unsafe source metadata");
    let temp = format!(".repomap-{}-{}.tmp", std::process::id(), a.bytes.start);
    let mut f: File =
        openat(&dir, temp.as_str(), OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW, Mode::from_raw_mode(0o600))?.into();
    let result = (|| -> Result<()> {
        f.write_all(next.as_bytes())?;
        f.set_permissions(meta.permissions())?;
        f.sync_all()?;
        let check = read()?;
        let now = check.metadata()?;
        ensure!(
            now.nlink() == 1
                && cli_policy::rmp_edit_meta_unchanged(
                    meta.dev(),
                    meta.ino(),
                    u64::from(meta.mode()),
                    now.dev(),
                    now.ino(),
                    u64::from(now.mode()),
                ) != 0,
            "source replaced"
        );
        let mut content = String::new();
        check.take(1_000_001).read_to_string(&mut content)?;
        ensure!(content == source, "source changed during edit");
        renameat(&dir, temp.as_str(), &dir, name)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = unlinkat(&dir, temp.as_str(), AtFlags::empty());
    }
    result
}

#[cfg(not(unix))]
fn commit(_: &Path, _: &Anchor, _: &str, _: &str) -> Result<()> {
    anyhow::bail!("atomic edits require Unix, preview only on this platform")
}
