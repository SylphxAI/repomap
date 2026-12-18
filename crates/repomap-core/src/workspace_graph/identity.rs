use super::*;

/// An identity one member publishes: `key` of a `kind` (ecosystem or contract
/// type), living under `dir` (relative to the member root, "" for the root).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Published {
    pub kind: String,
    pub key: String,
    pub dir: String,
}

/// An import a file makes: the identities it could name, most specific first,
/// each with the path inside the package it reaches (`None`: the whole package).
#[derive(Debug, Clone)]
pub struct Consumed {
    pub file: u32,
    pub candidates: Vec<(String, Option<String>)>,
}

/// Where identities come from. Implement this for proto/OpenAPI contracts.
pub trait IdentitySource: Send + Sync {
    /// The kind published keys carry (matches `Published::kind`).
    fn kind(&self) -> &'static str;
    fn published(&self, member: &Member) -> Vec<Published>;
    fn consumed(&self, member: &Member) -> Vec<Consumed>;
}

/// The built-in package ecosystems.
pub fn builtin_sources() -> Vec<Arc<dyn IdentitySource>> {
    vec![
        Arc::new(Npm),
        Arc::new(CargoCrates),
        Arc::new(GoModules),
        Arc::new(PythonProjects),
    ]
}

fn manifests<'a>(m: &'a Member, name: &'a str) -> impl Iterator<Item = (String, String)> + 'a {
    m.index
        .files
        .iter()
        .filter(move |f| f.path == name || f.path.ends_with(&format!("/{name}")))
        .filter(|f| !f.path.split('/').any(|s| s == "node_modules"))
        .filter_map(move |f| {
            let text = std::fs::read_to_string(m.root.join(&f.path)).ok()?;
            let dir = f.path.rsplit_once('/').map_or("", |(d, _)| d).to_string();
            Some((dir, text))
        })
}

fn import_files<'a>(
    m: &'a Member,
    langs: &'a [Lang],
) -> impl Iterator<Item = (u32, &'a Vec<String>)> + 'a {
    m.index
        .files
        .iter()
        .enumerate()
        .filter(move |(_, f)| f.lang.is_some_and(|l| langs.contains(&l)))
        .map(|(i, _)| (i as u32, &m.index.imports_raw[i]))
}

/// The value of `key = "value"` inside TOML section `[section]` (first match).
fn toml_value(text: &str, section: &str, key: &str) -> Option<String> {
    let mut cur = String::new();
    for line in text.lines() {
        let line = line.trim();
        if let Some(s) = line.strip_prefix('[') {
            cur = s.trim_end_matches(']').trim().to_string();
            continue;
        }
        if cur == section {
            if let Some((k, v)) = line.split_once('=') {
                if k.trim() == key {
                    let v = v.trim().trim_matches(|c| c == '"' || c == '\'');
                    return Some(v.to_string());
                }
            }
        }
    }
    None
}

struct Npm;

impl IdentitySource for Npm {
    fn kind(&self) -> &'static str {
        "npm"
    }
    fn published(&self, m: &Member) -> Vec<Published> {
        manifests(m, "package.json")
            .filter_map(|(dir, text)| {
                let v: serde_json::Value = serde_json::from_str(&text).ok()?;
                let name = v.get("name")?.as_str()?.to_string();
                Some(Published {
                    kind: "npm".into(),
                    key: name,
                    dir,
                })
            })
            .collect()
    }
    fn consumed(&self, m: &Member) -> Vec<Consumed> {
        let langs = [Lang::TypeScript, Lang::Tsx, Lang::JavaScript];
        import_files(m, &langs)
            .filter_map(|(file, specs)| {
                let candidates: Vec<_> = specs
                    .iter()
                    .filter(|s| {
                        !s.starts_with('.') && !s.starts_with('/') && !s.starts_with("node:")
                    })
                    .map(|s| {
                        let n = if s.starts_with('@') { 2 } else { 1 };
                        let mut it = s.splitn(n + 1, '/');
                        let name: Vec<&str> = it.by_ref().take(n).collect();
                        (
                            name.join("/"),
                            it.next().filter(|r| !r.is_empty()).map(str::to_string),
                        )
                    })
                    .collect();
                (!candidates.is_empty()).then_some(Consumed { file, candidates })
            })
            .collect()
    }
}

struct CargoCrates;

impl IdentitySource for CargoCrates {
    fn kind(&self) -> &'static str {
        "cargo"
    }
    fn published(&self, m: &Member) -> Vec<Published> {
        manifests(m, "Cargo.toml")
            .filter_map(|(dir, text)| {
                let name = toml_value(&text, "package", "name")?;
                // The import identifier is the `[lib] name`, else the package name.
                let ident = toml_value(&text, "lib", "name").unwrap_or(name);
                Some(Published {
                    kind: "cargo".into(),
                    key: ident.replace('-', "_"),
                    dir,
                })
            })
            .collect()
    }
    fn consumed(&self, m: &Member) -> Vec<Consumed> {
        import_files(m, &[Lang::Rust])
            .filter_map(|(file, specs)| {
                let candidates: Vec<_> = specs
                    .iter()
                    .filter(|s| !s.starts_with("mod:"))
                    .filter_map(|s| {
                        let first = s.trim_start_matches("::").split("::").next()?.trim();
                        let ok = !first.is_empty()
                            && first.chars().all(|c| c.is_alphanumeric() || c == '_');
                        (ok && !matches!(
                            first,
                            "crate" | "self" | "super" | "std" | "core" | "alloc"
                        ))
                        .then(|| (first.to_string(), None))
                    })
                    .collect();
                (!candidates.is_empty()).then_some(Consumed { file, candidates })
            })
            .collect()
    }
}

struct GoModules;

impl IdentitySource for GoModules {
    fn kind(&self) -> &'static str {
        "go"
    }
    fn published(&self, m: &Member) -> Vec<Published> {
        manifests(m, "go.mod")
            .filter_map(|(dir, text)| {
                let line = text
                    .lines()
                    .find_map(|l| l.trim().strip_prefix("module "))?;
                Some(Published {
                    kind: "go".into(),
                    key: line.trim().trim_matches('"').to_string(),
                    dir,
                })
            })
            .collect()
    }
    fn consumed(&self, m: &Member) -> Vec<Consumed> {
        import_files(m, &[Lang::Go])
            .filter_map(|(file, specs)| {
                let mut candidates = Vec::new();
                for s in specs.iter().filter(|s| s.contains('.') && s.contains('/')) {
                    // Longest module-path prefix first: `a.io/m/sub/pkg` -> `a.io/m/sub`, `a.io/m`.
                    let parts: Vec<&str> = s.split('/').collect();
                    for n in (2..=parts.len()).rev() {
                        let rest = parts[n..].join("/");
                        candidates.push((parts[..n].join("/"), (!rest.is_empty()).then_some(rest)));
                    }
                }
                (!candidates.is_empty()).then_some(Consumed { file, candidates })
            })
            .collect()
    }
}

struct PythonProjects;

fn py_norm(s: &str) -> String {
    s.to_ascii_lowercase().replace(['-', '.'], "_")
}

impl IdentitySource for PythonProjects {
    fn kind(&self) -> &'static str {
        "python"
    }
    fn published(&self, m: &Member) -> Vec<Published> {
        let mut out = Vec::new();
        for (dir, text) in manifests(m, "pyproject.toml") {
            let Some(name) = toml_value(&text, "project", "name")
                .or_else(|| toml_value(&text, "tool.poetry", "name"))
            else {
                continue;
            };
            out.push(Published {
                kind: "python".into(),
                key: py_norm(&name),
                dir: dir.clone(),
            });
            // The import name often differs: a top-level package dir (also under `src/`).
            for base in [
                dir.clone(),
                if dir.is_empty() {
                    "src".to_string()
                } else {
                    format!("{dir}/src")
                },
            ] {
                let prefix = if base.is_empty() {
                    String::new()
                } else {
                    format!("{base}/")
                };
                let mut seen = BTreeSet::new();
                for f in &m.index.files {
                    if let Some(rest) = f.path.strip_prefix(&prefix) {
                        if let Some((pkg, "__init__.py")) = rest
                            .split_once('/')
                            .and_then(|(p, r)| (!r.contains('/')).then_some((p, r)))
                        {
                            if seen.insert(pkg.to_string()) {
                                out.push(Published {
                                    kind: "python".into(),
                                    key: py_norm(pkg),
                                    dir: format!("{prefix}{pkg}"),
                                });
                            }
                        }
                    }
                }
            }
        }
        out
    }
    fn consumed(&self, m: &Member) -> Vec<Consumed> {
        import_files(m, &[Lang::Python])
            .filter_map(|(file, specs)| {
                let candidates: Vec<_> = specs
                    .iter()
                    .filter(|s| !s.starts_with('.') && !s.is_empty())
                    .map(|s| {
                        let mut it = s.split('.');
                        let top = py_norm(it.next().unwrap_or(""));
                        let rest: Vec<&str> = it.collect();
                        (top, (!rest.is_empty()).then(|| rest.join("/")))
                    })
                    .collect();
                (!candidates.is_empty()).then_some(Consumed { file, candidates })
            })
            .collect()
    }
}
