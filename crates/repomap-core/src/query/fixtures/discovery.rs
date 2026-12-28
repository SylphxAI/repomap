//! Literal discovery settings only. Never expand config into paths to open:
//! patterns can only filter the existing, bounded source inventory.
#![forbid(unsafe_code)]
use super::*;

#[derive(Default)]
pub(super) struct Discovery {
    roots: Vec<String>,
    files: Vec<String>,
    pub implicit: Vec<String>,
}
impl Discovery {
    pub fn read(root: &Path) -> Self {
        for file in ["pytest.toml", ".pytest.toml", "pytest.ini", ".pytest.ini", "pyproject.toml", "tox.ini", "setup.cfg"] {
            let Ok(src) = source(root, file) else { continue };
            let mut cfg = Self::default();
            let mut found = false;
            let mut key = "";
            for line in src.lines() {
                let line = line.split('#').next().unwrap_or_default().trim();
                if line.starts_with('[') && line.ends_with(']') {
                    if found {
                        break;
                    }
                    found = matches!(line, "[pytest]" | "[tool:pytest]" | "[tool.pytest.ini_options]" | "[tool.pytest]");
                    continue;
                }
                if !found {
                    continue;
                }
                let value = if let Some((k, v)) = line.split_once('=') {
                    key = k.trim();
                    v
                } else {
                    line
                };
                let dest = match key {
                    "testpaths" => &mut cfg.roots,
                    "python_files" => &mut cfg.files,
                    "usefixtures" => &mut cfg.implicit,
                    _ => continue,
                };
                dest.extend(value.split(|c: char| c.is_whitespace() || "[],\"'".contains(c)).filter(|s| !s.is_empty()).map(String::from));
            }
            if found || file.ends_with("pytest.ini") {
                return cfg;
            }
        }
        Self::default()
    }
    pub fn candidate(&self, path: &Path, name: &str) -> bool {
        if name == "conftest.py" || !name.ends_with(".py") {
            return false;
        }
        if !self.roots.is_empty()
            && !self.roots.iter().any(|r| r == "." || r.contains(['*', '?']) || path.starts_with(r.trim_start_matches("./")))
        {
            return false;
        }
        if self.files.is_empty() {
            return name.starts_with("test_") || name.ends_with("_test.py");
        }
        self.files.iter().any(|pat| match pat.split_once('*') {
            Some((start, end)) => name.starts_with(start) && name.ends_with(end),
            None => name == pat,
        })
    }
}
