use super::*;
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct GitInfo {
    pub commit: Option<String>,
    pub branch: Option<String>,
    pub remote_web: Option<String>,
}

fn git(root: &Path, args: &[&str]) -> Option<String> {
    let out = command(root).args(args).output().ok()?;
    if !out.status.success() {
        return None;
    }
    let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (!s.is_empty()).then_some(s)
}

pub fn git_info(root: &Path) -> GitInfo {
    let commit = git(root, &["rev-parse", "HEAD"]);
    let branch = git(root, &["rev-parse", "--abbrev-ref", "HEAD"]);
    let remote_web = git(root, &["remote", "get-url", "origin"]).and_then(|u| remote_to_web(&u));
    GitInfo { commit, branch, remote_web }
}

/// Live Git metadata and the graph depend only on the checkout, not each
/// other. Keep both local to this build, and never cache them across edits.
pub(super) fn with_git_info(root: &Path, build: impl FnOnce() -> Result<Index>) -> Result<Index> {
    std::thread::scope(|scope| {
        let metadata = scope.spawn(|| git_info(root));
        let mut index = build()?;
        index.git = metadata.join().map_err(|_| anyhow::anyhow!("Git metadata worker failed"))?;
        Ok(index)
    })
}

pub(super) fn remote_to_web(url: &str) -> Option<String> {
    let u = url.trim().trim_end_matches(".git");
    if let Some(rest) = u.strip_prefix("git@") {
        let (host, path) = rest.split_once(':')?;
        return Some(format!("https://{host}/{path}"));
    }
    if u.starts_with("https://") || u.starts_with("http://") {
        // Drop credentials if any.
        let (scheme, rest) = u.split_once("://")?;
        let rest = rest.rsplit_once('@').map_or(rest, |(_, r)| r);
        return Some(format!("{scheme}://{rest}"));
    }
    None
}

/// Reject a user-supplied git ref that git would read as an option (for
/// example `--output=/path`), or that is empty or holds a NUL byte.
pub fn check_ref(r: &str) -> Result<&str, String> {
    if r.starts_with('-') {
        return Err(format!("invalid git ref `{r}`: a ref must not start with `-`"));
    }
    if r.is_empty() || r.contains('\0') {
        return Err("invalid git ref: empty or contains a NUL byte".to_string());
    }
    Ok(r)
}

pub fn git_run(root: &Path, args: &[&str]) -> Option<String> {
    git(root, args)
}

pub(crate) fn command(root: &Path) -> std::process::Command {
    let mut git = std::process::Command::new("git");
    git.arg("-C")
        .arg(root)
        .args([
            "--no-pager",
            "--no-optional-locks",
            "--no-replace-objects",
            "-c",
            "core.fsmonitor=false",
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "log.showSignature=false",
        ])
        .env("GIT_NO_LAZY_FETCH", "1")
        .env("GIT_TERMINAL_PROMPT", "0");
    git
}

/// Small commits provide pairing evidence. Always pin history to the indexed
/// revision and never inspect another branch, reflog or descendant commit.
pub(crate) fn history(idx: &Index) -> std::collections::BTreeMap<u32, Vec<(u32, u32)>> {
    let mut totals = std::collections::BTreeMap::<u32, std::collections::BTreeMap<u32, u32>>::new();
    let Some(commit) = idx.git.commit.as_ref() else { return Default::default() };
    let Some(log) = git(
        &idx.root,
        &[
            "log",
            "--no-textconv",
            "--no-ext-diff",
            "--no-renames",
            "--no-merges",
            "-n",
            "128",
            "--format=%x00",
            "--name-only",
            "-z",
            commit,
            "--",
            ".",
        ],
    ) else {
        return Default::default();
    };
    for record in log.split("\0\0") {
        let ids = record.split('\0').filter_map(|s| idx.path_ix.get(s.trim_start_matches('\n')).copied()).take(13).collect::<Vec<_>>();
        if !(2..=12).contains(&ids.len()) {
            continue;
        }
        for &a in &ids {
            for &b in &ids {
                if a != b {
                    *totals.entry(a).or_default().entry(b).or_default() += 1;
                }
            }
        }
    }
    totals
        .into_iter()
        .map(|(a, counts)| {
            let mut pairs = counts.into_iter().collect::<Vec<_>>();
            pairs.sort_by_key(|&(b, n)| (std::cmp::Reverse(n), b));
            pairs.truncate(8);
            (a, pairs)
        })
        .collect()
}
