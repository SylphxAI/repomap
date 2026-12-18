use super::*;
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct GitInfo {
    pub commit: Option<String>,
    pub branch: Option<String>,
    pub remote_web: Option<String>,
}

fn git(root: &Path, args: &[&str]) -> Option<String> {
    let out = std::process::Command::new("git").arg("-C").arg(root).args(args).output().ok()?;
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
