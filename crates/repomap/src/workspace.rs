//! In-memory indexes per repository root, refreshed when files change.

use anyhow::Result;
use notify::event::{AccessKind, AccessMode};
use notify::{Config, Event, EventKind, EventKindMask, RecommendedWatcher, RecursiveMode, Watcher};
use repomap_core::index::live::{LiveIndex, LiveResult};
use repomap_core::{BuildOptions, Index};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

struct Entry {
    index: Arc<Index>,
    checked: Instant,
    /// Deferred fixture paths a query has asked for; kept for later calls.
    include: Vec<String>,
}

/// Keep filesystem work outside the roots lock. Concurrent warmup and queries
/// share one build per root while unrelated roots make progress independently.
#[derive(Default)]
struct Slot {
    entry: Option<Entry>,
    live: Option<LiveIndex>,
    live_dirty: Arc<AtomicBool>,
    dirty: Arc<AtomicBool>,
    watcher: Option<RecommendedWatcher>,
}

#[derive(Default)]
pub struct Workspace {
    entries: Mutex<HashMap<PathBuf, Arc<Mutex<Slot>>>>,
    one_shot: bool,
}

fn path_affects_index(root: &Path, path: &Path) -> bool {
    // Never match an ancestor of the repository itself (e.g. /build/repo).
    let Ok(relative) = path.strip_prefix(root) else { return true };
    let mut parts = relative.iter();
    while let Some(part) = parts.next() {
        let Some(name) = part.to_str() else { return true };
        if name == ".git" {
            // The walker reads Git exclusion rules, even in nested repositories.
            // Changes to the index, refs, logs and object store aren't source edits.
            return matches!(
                parts.next().and_then(|p| p.to_str()),
                None | Some("info" | "config" | "config.worktree" | "commondir" | "gitdir")
            );
        }
        if repomap_core::index::is_ignored_directory(name) {
            return false;
        }
    }
    true
}

fn changes_index(root: &Path, event: &Event) -> bool {
    // In particular, Linux reports opening and reading the files we index.
    // Treat close-after-write and overflow flags as invalidations.
    if event.need_rescan() {
        return true;
    }
    if let EventKind::Access(access) = event.kind {
        if !matches!(access, AccessKind::Close(AccessMode::Write)) {
            return false;
        }
    }
    // A rename can cross the ignore boundary in either direction. Unknown
    // paths also require a recheck rather than assuming nothing changed.
    event.paths.is_empty() || event.paths.iter().any(|p| path_affects_index(root, p))
}

// Subscribe only to potential changes. Filtering opens in the callback is
// too late: concurrent readers can overflow each other's OS queues, which
// correctly forces a full recheck even when nothing was written.
fn watch_config() -> Config {
    Config::default().with_follow_symlinks(false).with_event_kinds(EventKindMask::CORE | EventKindMask::ACCESS_CLOSE)
}

fn watch(root: &Path, dirty: Arc<AtomicBool>, live_dirty: Arc<AtomicBool>) -> notify::Result<RecommendedWatcher> {
    let watched = root.to_path_buf();
    let callback = move |result: notify::Result<Event>| {
        if result.as_ref().map_or(true, |event| changes_index(&watched, event)) {
            dirty.store(true, Ordering::Release);
            live_dirty.store(true, Ordering::Release);
        }
    };
    let mut watcher = RecommendedWatcher::new(callback, watch_config())?;
    watcher.watch(root, RecursiveMode::Recursive)?;
    Ok(watcher)
}

const RECHECK: Duration = Duration::from_millis(1500);

impl Workspace {
    /// One-shot CLI commands never have to observe a later edit.
    pub fn one_shot() -> Self {
        Self { one_shot: true, ..Default::default() }
    }

    fn slot(&self, root: &Path) -> Arc<Mutex<Slot>> {
        let mut entries = self.entries.lock().unwrap();
        if let Some(slot) = entries.get(root) {
            return slot.clone();
        }
        let slot = Arc::new(Mutex::new(Slot::default()));
        entries.insert(root.to_path_buf(), slot.clone());
        slot
    }

    pub(crate) fn invalidate(&self, root: &Path) {
        if let Ok(root) = root.canonicalize() {
            let cell = self.slot(&root);
            let slot = cell.lock().unwrap();
            slot.dirty.store(true, Ordering::Release);
            slot.live_dirty.store(true, Ordering::Release);
        }
    }

    /// A fixed base until the watcher observes a change. Unlike a task brief,
    /// a buffer request must not force a fingerprint walk or a regular build.
    pub fn live(&self, root: &Path, query: &str, limit: usize, buffer: Option<(&str, &str)>) -> Result<LiveResult> {
        let root = root.canonicalize()?;
        let cell = self.slot(&root);
        let mut slot = cell.lock().unwrap();
        if !self.one_shot {
            slot.subscribe(&root);
        }
        // A one-shot command, or a failed subscription, cannot safely reuse a base.
        if slot.watcher.is_none() {
            return LiveIndex::build(&root)?.query(query, limit, buffer);
        }
        // Clear before building: events arriving during the build stay pending,
        // and a failed rebuild must never allow reuse of the stale index.
        if slot.live_dirty.swap(false, Ordering::AcqRel) || slot.live.as_ref().is_some_and(LiveIndex::model_arrived) {
            slot.live = None;
        }
        if slot.live.is_none() {
            slot.live = Some(LiveIndex::build(&root)?);
        }
        slot.live.as_mut().unwrap().query(query, limit, buffer)
    }

    pub fn get(&self, root: &Path) -> Result<Arc<Index>> {
        self.get_with(root, &[])
    }

    /// The index for `root`, with fixture paths that a query targets indexed
    /// too: `targets` that point into (or at) a deferred fixture tree.
    pub fn get_with(&self, root: &Path, targets: &[String]) -> Result<Arc<Index>> {
        let root = root.canonicalize()?;
        let cell = self.slot(&root);
        let mut slot = cell.lock().unwrap();
        if slot.entry.is_none() && !self.one_shot {
            // Subscribe before the first walk. Missing backend, watch limits and
            // dropped events fall back to the same periodic verification.
            slot.subscribe(&root);
        }
        // Consume before scanning. Events arriving during the walk or rebuild
        // stay pending for the next request. Never clear the flag afterwards.
        let dirty = slot.dirty.swap(false, Ordering::AcqRel);
        let result = slot.refresh(&root, targets, dirty);
        if result.is_err() {
            slot.dirty.store(true, Ordering::Release);
        }
        result
    }
}

impl Slot {
    fn subscribe(&mut self, root: &Path) {
        if self.watcher.is_none() {
            self.watcher = watch(root, self.dirty.clone(), self.live_dirty.clone()).ok();
        }
    }

    fn refresh(&mut self, root: &Path, targets: &[String], dirty: bool) -> Result<Arc<Index>> {
        let mut include = Vec::new();
        if let Some(e) = &mut self.entry {
            let due = dirty || e.checked.elapsed() >= RECHECK;
            if !due && (targets.is_empty() || e.index.deferred.is_empty()) {
                return Ok(e.index.clone());
            }
            include = e.include.clone();
            let before = include.len();
            for t in targets {
                if let Some(p) = deferred_target(&e.index, t, &include) {
                    if !include.contains(&p) {
                        include.push(p);
                    }
                }
            }
            if include.len() == before {
                if !due {
                    return Ok(e.index.clone());
                }
                // Rebuild when files changed or the embedding model arrived.
                let opts = BuildOptions { include: include.clone(), ..Default::default() };
                // A dirty mount must already revalidate membership and stamps in attach.
                // Avoid a redundant complete walk before that pass.
                let refresh_mount = dirty && opts.use_cache && std::env::var_os("REPOMAP_BASE").is_some();
                if !refresh_mount
                    && repomap_core::index::fingerprint(root, &opts).ok() == Some(e.index.fingerprint)
                    && e.index.model_id == repomap_core::semantic::model_id()
                {
                    e.checked = Instant::now();
                    return Ok(e.index.clone());
                }
            }
        } else {
            // First build: include the normalised path-like targets up front
            // (harmless when not in a fixture tree) so it builds once.
            for t in targets {
                let t = t.trim().trim_start_matches("./");
                let t = match t.rsplit_once(':') {
                    Some((p, l)) if !l.is_empty() && l.bytes().all(|b| b.is_ascii_digit()) => p,
                    _ => t,
                };
                let t = t.trim_end_matches('/');
                if !t.is_empty() && (t.contains('/') || t.contains('.')) && !include.iter().any(|i| i == t) {
                    include.push(t.to_string());
                }
            }
        }
        let opts = BuildOptions { include: include.clone(), ..Default::default() };
        let mut index = Arc::new(Index::refresh(root, &opts, self.entry.as_ref().map(|e| e.index.as_ref()))?);
        // A first call may already target a fixture tree: include and rebuild
        // (the per-file cache makes the second build cheap).
        let extra: Vec<String> =
            targets.iter().filter_map(|t| deferred_target(&index, t, &include)).filter(|p| !include.contains(p)).collect();
        if !extra.is_empty() {
            include.extend(extra);
            let opts = BuildOptions { include: include.clone(), ..Default::default() };
            index = Arc::new(Index::build(root, &opts)?);
        }
        self.entry = Some(Entry { index: index.clone(), checked: Instant::now(), include });
        Ok(index)
    }
}

/// The path to include when `target` (a file, `file:line`, or directory)
/// points into or at a deferred fixture tree.
fn deferred_target(index: &Index, target: &str, include: &[String]) -> Option<String> {
    let t = target.trim().trim_start_matches("./");
    let t = match t.rsplit_once(':') {
        Some((p, l)) if !l.is_empty() && l.bytes().all(|b| b.is_ascii_digit()) => p,
        _ => t,
    };
    let t = t.trim_end_matches('/');
    if t.is_empty() || !t.contains('/') && !t.contains('.') {
        return None;
    }
    // Already covered by an include, or already indexed: nothing to rebuild.
    if repomap_core::index::included(t, include) || index.path_ix.contains_key(t) {
        return None;
    }
    let under = |a: &str, b: &str| a.len() > b.len() && a.starts_with(b) && a.as_bytes()[b.len()] == b'/';
    index.deferred.iter().any(|d| d.dir == t || under(t, &d.dir) || under(&d.dir, t)).then(|| t.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn reads_do_not_trigger_rechecks() {
        let mask = watch_config().event_kinds();
        assert!(!mask.intersects(EventKindMask::ACCESS_OPEN | EventKindMask::ACCESS_CLOSE_NOWRITE));
        assert!(mask.contains(EventKindMask::CORE | EventKindMask::ACCESS_CLOSE));
        let root = Path::new("repo");
        assert!(!changes_index(root, &Event::new(EventKind::Access(AccessKind::Open(AccessMode::Any)))));
        assert!(!changes_index(root, &Event::new(EventKind::Access(AccessKind::Close(AccessMode::Read)))));
        assert!(changes_index(root, &Event::new(EventKind::Access(AccessKind::Close(AccessMode::Write)))));
        assert!(changes_index(root, &Event::new(EventKind::Any)));
    }

    #[test]
    fn filters_build_and_git_noise_but_keeps_renames_and_ignore_changes() {
        use notify::event::{Flag, ModifyKind, RenameMode};
        let root = Path::new("build/repo");
        let event = |p: &str| Event::new(EventKind::Modify(ModifyKind::Any)).add_path(root.join(p));
        for p in ["build/output.js", "pkg/node_modules/lib/a.ts", "target/debug/build/x.rs", ".git/index.lock", "sub/.git/objects/id"] {
            assert!(!changes_index(root, &event(p)), "{p}");
        }
        for p in ["src/build.rs", "build-tools/x.js", ".gitignore", ".repomapignore", ".ignore", ".git/info/exclude", "sub/.git/info"] {
            assert!(changes_index(root, &event(p)), "{p}");
        }
        let rename = Event::new(EventKind::Modify(ModifyKind::Name(RenameMode::Both)));
        let rename = rename.add_path(root.join("build/new.js")).add_path(root.join("src/new.js"));
        assert!(changes_index(root, &rename));
        assert!(changes_index(root, &event("build/new.js").set_flag(Flag::Rescan)));
        assert!(changes_index(root, &Event::new(EventKind::Any).add_path(PathBuf::from("other/target/a"))));
    }

    #[test]
    fn dirty_rechecks_are_immediate_and_polling_still_recovers_missed_events() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        let file = root.join("app.py");
        fs::write(&file, "def old(): pass").unwrap();
        // Use a manual signal so this test works on hosts without a watcher.
        let ws = Workspace::one_shot();
        let old = ws.get(&root).unwrap();
        let slot = ws.slot(&root);
        let dirty = slot.lock().unwrap().dirty.clone();
        assert!(slot.lock().unwrap().watcher.is_none());
        fs::write(&file, "def replacement(): pass").unwrap();
        dirty.store(true, Ordering::Release);
        let new = ws.get(&root).unwrap();
        assert!(old.by_name.contains_key("old"));
        assert!(new.by_name.contains_key("replacement"));
        assert!(!new.by_name.contains_key("old"));
        dirty.store(true, Ordering::Release);
        assert!(Arc::ptr_eq(&new, &ws.get(&root).unwrap()));
        fs::remove_file(file).unwrap();
        slot.lock().unwrap().entry.as_mut().unwrap().checked = Instant::now() - RECHECK;
        assert!(!ws.get(&root).unwrap().by_name.contains_key("replacement"));
    }

    #[test]
    fn live_without_notifications_keeps_no_base_and_does_not_consume_regular_invalidation() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        let ws = Workspace::one_shot(); // exercise the no-watcher fallback deterministically
        ws.invalidate(&root);
        for start in [1, 3] {
            let source = format!("{}def refund_invoice(): pass\n", "\n".repeat(start - 1));
            fs::write(root.join("app.py"), source).unwrap();
            let result = ws.live(&root, "refund_invoice", 1, None).unwrap();
            assert_eq!(serde_json::to_value(result).unwrap()["hits"][0]["start"], start);
            let cell = ws.slot(&root);
            let slot = cell.lock().unwrap();
            assert!(slot.entry.is_none() && slot.live.is_none());
            assert!(slot.dirty.load(Ordering::Acquire));
            assert!(slot.live_dirty.load(Ordering::Acquire));
        }
    }

    #[test]
    fn canonical_roots_have_independent_build_locks() {
        let ws = Workspace::one_shot();
        let a = tempfile::tempdir().unwrap();
        let b = tempfile::tempdir().unwrap();
        let first = ws.slot(&a.path().canonicalize().unwrap());
        let _held = first.lock().unwrap();
        assert!(ws.slot(&a.path().join(".").canonicalize().unwrap()).try_lock().is_err());
        assert!(ws.slot(&b.path().canonicalize().unwrap()).try_lock().is_ok());
    }
}
