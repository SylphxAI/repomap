use super::*;

pub(super) struct Modules<'a> {
    paths: HashMap<&'a str, usize>,
    packages: HashSet<&'a str>,
    pub(super) targets: Vec<Vec<Option<Scope<'a>>>>,
}
impl<'a> Modules<'a> {
    pub(super) fn new(files: &'a [Unit]) -> Self {
        let mut m = Modules {
            paths: files.iter().enumerate().map(|(i, f)| (f.path.as_str(), i)).collect(),
            packages: files.iter().filter(|u| u.family == "go").map(|u| parent_dir(&u.path)).collect(),
            targets: Vec::new(),
        };
        m.targets = files.iter().map(|f| f.facts.imports.iter().map(|s| m.resolve(f, s)).collect()).collect();
        m
    }
    fn file(&self, base: &str, extensions: &[&str]) -> Option<Scope<'a>> {
        extensions.iter().find_map(|e| self.paths.get(format!("{base}{e}").as_str()).copied().map(File))
    }
    fn js(&self, base: &str) -> Option<Scope<'a>> {
        for (suffix, exts) in [(".js", [".ts", ".tsx"]), (".mjs", [".mts", ".ts"]), (".jsx", [".tsx", ".ts"]), (".cjs", [".cts", ".ts"])] {
            if let Some(path) = base.strip_suffix(suffix) {
                return self.file(path, &exts).or_else(|| self.file(base, &[""]));
            }
        }
        self.file(base, &["", ".ts", ".tsx", ".js", ".jsx", ".mjs", ".mts", "/index.ts", "/index.tsx", "/index.js"])
    }
    pub(super) fn rust_module(&self, path: &str, spec: &str) -> Option<Scope<'a>> {
        let dir = parent_dir(path);
        let base = path.strip_suffix(".rs")?;
        let mut module = match base.rsplit('/').next()? {
            "main" | "lib" | "mod" => dir,
            _ => base,
        };
        let mut parts = spec.split("::").peekable();
        while let Some(p) = parts.peek() {
            match *p {
                "crate" => {
                    module = dir
                        .split_once("/src/")
                        .map_or_else(|| if dir.starts_with("src/") { "src" } else { dir }, |(root, _)| &dir[..root.len() + 4])
                }
                "super" => module = parent_dir(module),
                "self" => {}
                _ => break,
            }
            parts.next();
        }
        let rest = parts.collect::<Vec<_>>().join("/");
        if rest.is_empty() {
            return self.file(&join(module, "mod"), &[".rs"]).or_else(|| self.file(&join(module, "lib"), &[".rs"]));
        }
        self.file(&join(module, &rest), &[".rs", "/mod.rs"]).or_else(|| self.file(&join(dir, &rest), &[".rs", "/mod.rs"]))
    }
    fn resolve(&self, f: &Unit, s: &str) -> Option<Scope<'a>> {
        let dir = parent_dir(&f.path);
        match f.family {
            "js" if s.starts_with('.') => self.js(&join(dir, s)),
            "js" => {
                let sub = s.strip_prefix("@/").or_else(|| s.strip_prefix("~/")).unwrap_or(s);
                self.js(&join("src", sub)).or_else(|| self.js(sub)).or_else(|| self.js(&join("packages", &format!("{sub}/src"))))
            }
            "python" => {
                let sub = s.trim_start_matches('.');
                let rel = sub.replace('.', "/");
                let mut d = dir;
                let find = |root: &str| {
                    if rel.is_empty() {
                        return self.file(&join(root, "__init__"), &[".py"]);
                    }
                    self.file(&join(root, &rel), &[".py", "/__init__.py", ".pyi"])
                };
                if sub != s {
                    for _ in 1..s.len() - sub.len() {
                        d = parent_dir(d);
                    }
                    return find(d);
                }
                find("").or_else(|| find("src")).or_else(|| find(dir))
            }
            "rust" => {
                let path = s.split(" as ").next()?;
                let module = path.strip_prefix("mod:").or_else(|| path.rsplit_once("::").map(|(m, _)| m))?;
                self.rust_module(&f.path, module)
            }
            "go" => {
                let mut tail = s;
                loop {
                    if let Some(&d) = self.packages.get(tail) {
                        return Some(Package("go", d));
                    }
                    tail = tail.split_once('/')?.1;
                }
            }
            "c" => self.file(&join(dir, s), &[""]),
            "java" | "kotlin" => self.file(&s.replace('.', "/"), &[".java", ".kt"]),
            _ => None,
        }
    }
}

impl Links<'_> {
    pub(super) fn imported(&self, scope: Scope<'_>, owner: &str, name: &str, arity: Option<usize>) -> Option<usize> {
        self.forward(scope, owner, name, arity, &mut 64, false)
    }
    // Bound recursion and fan-out together; a partial traversal isn't proof.
    fn forward(&self, scope: Scope<'_>, owner: &str, name: &str, arity: Option<usize>, budget: &mut u8, star: bool) -> Option<usize> {
        let local = |n: &str| self.names.get(scope, owner, n, arity);
        let File(i) = scope else { return local(name) };
        if *budget == 0 {
            return Some(MANY);
        }
        *budget -= 1;
        let u = &self.files[i];
        let exports = &u.facts.reexports;
        let pos = exports.partition_point(|e| e.name.as_ref() < name);
        if let Some(e) = exports.get(pos).filter(|e| e.name.as_ref() == name) {
            if exports.get(pos + 1).is_some_and(|e| e.name.as_ref() == name) {
                return Some(MANY);
            }
            let key = e.original.as_deref().unwrap_or(name);
            let Some(slot) = e.import else { return local(key) };
            return self.forward(self.imports.targets[i][slot as usize]?, owner, key, arity, budget, false);
        }
        let mut found = None;
        if name != "default" {
            let start = exports.partition_point(|e| e.name.as_ref() < "*");
            for e in exports[start..].iter().take_while(|e| e.name.as_ref() == "*") {
                let Some(next) = self.imports.targets[i][e.import? as usize] else { continue };
                if let Some(id) = self.forward(next, owner, name, arity, budget, true) {
                    if found.is_some_and(|prev| prev != id) || id == MANY {
                        return Some(MANY);
                    }
                    found = Some(id);
                }
            }
        }
        if found.is_some() || star {
            found
        } else {
            local(name)
        }
    }
}
