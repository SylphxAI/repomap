use super::aliases::Aliases;
use super::*;

pub(super) struct Resolver<'a> {
    index: &'a Index,
    /// file name -> file ids
    by_filename: HashMap<&'a str, Vec<u32>>,
    /// path without extension -> file ids
    by_stem_path: HashMap<String, Vec<u32>>,
    /// dir -> code file ids
    by_dir: HashMap<&'a str, Vec<u32>>,
    /// file stem (or package dir for `__init__`) -> code file ids
    by_stem_name: HashMap<&'a str, Vec<u32>>,
    /// every trailing segment run of a dir (`a/b/c` -> `c`, `b/c`, `a/b/c`) -> dirs
    dir_suffix: HashMap<String, Vec<&'a str>>,
    aliases: Aliases,
    /// npm workspace package name -> package dir
    js_packages: Vec<(String, String)>,
    /// Go module path -> directory, longer names first for nested modules.
    go_modules: Vec<(String, &'a str)>,
    /// Rust crate name (underscored) -> src dir
    crates: HashMap<String, String>,
}

impl<'a> Resolver<'a> {
    pub(super) fn new(index: &'a Index) -> Self {
        let aliases = Aliases::load(index, |id| index.verified_source(id).ok());
        Self::build(index, aliases, |id| std::fs::read_to_string(index.root.join(&index.files[id as usize].path)).ok())
    }

    pub(super) fn for_editor(index: &'a Index, file: u32) -> anyhow::Result<Option<Self>> {
        // Unlike a best-effort build, the editor must resolve against the exact
        // indexed inputs. Parse the verified bytes, never reopen the file.
        let mut error = None;
        let mut read = |id| {
            if error.is_some() {
                return None;
            }
            if id == file {
                error = Some("cannot edit resolver configuration; rebuild index");
                return None;
            }
            index.verified_source(id).inspect_err(|_| error = Some("resolver input changed; rebuild index")).ok()
        };
        // Even a buffer without imports can be a transitive `extends` target.
        let aliases = Aliases::load(index, &mut read);
        let resolver = (!index.imports_raw[file as usize].is_empty()).then(|| Self::build(index, aliases, read));
        if let Some(message) = error {
            anyhow::bail!(message);
        }
        Ok(resolver)
    }

    fn build(index: &'a Index, aliases: Aliases, mut read_manifest: impl FnMut(u32) -> Option<String>) -> Self {
        let mut by_filename: HashMap<&str, Vec<u32>> = HashMap::new();
        let mut by_stem_path: HashMap<String, Vec<u32>> = HashMap::new();
        let mut by_dir: HashMap<&str, Vec<u32>> = HashMap::new();
        let mut js_packages = Vec::new();
        let mut crates = HashMap::new();
        let mut go_modules = Vec::new();
        let bindings = super::bindings::enabled();
        for (i, f) in index.files.iter().enumerate() {
            let name = f.path.rsplit('/').next().unwrap_or(&f.path);
            by_filename.entry(name).or_default().push(i as u32);
            if f.lang.is_some() {
                by_stem_path.entry(strip_ext(&f.path).to_string()).or_default().push(i as u32);
                by_dir.entry(parent_dir(&f.path)).or_default().push(i as u32);
            }
            if name == "package.json" && !f.path.contains("node_modules/") {
                if let Some(txt) = read_manifest(i as u32) {
                    if let Ok(v) = serde_json::from_str::<serde_json::Value>(&txt) {
                        if let Some(n) = v.get("name").and_then(|n| n.as_str()) {
                            js_packages.push((n.to_string(), parent_dir(&f.path).to_string()));
                        }
                    }
                }
            }
            if bindings && name == "go.mod" {
                if let Some(text) = read_manifest(i as u32) {
                    let module = text.lines().find_map(|line| {
                        let mut words = line.split_whitespace();
                        if words.next()? != "module" {
                            return None;
                        }
                        Some(words.next()?.trim_matches(['"', '`']))
                    });
                    if let Some(module) = module.filter(|m| !m.is_empty()) {
                        go_modules.push((module.to_owned(), parent_dir(&f.path)));
                    }
                }
            }
            if name == "Cargo.toml" {
                if let Some(txt) = read_manifest(i as u32) {
                    let mut in_pkg = false;
                    for line in txt.lines() {
                        let l = line.trim();
                        if l.starts_with('[') {
                            in_pkg = l == "[package]";
                        } else if in_pkg && l.starts_with("name") {
                            if let Some(v) = l.split('"').nth(1) {
                                let dir = parent_dir(&f.path);
                                let src = if dir.is_empty() { "src".to_string() } else { format!("{dir}/src") };
                                crates.insert(v.replace('-', "_"), src);
                            }
                        }
                    }
                }
            }
        }
        js_packages.sort_by_key(|a| std::cmp::Reverse(a.0.len()));
        let mut by_stem_name: HashMap<&str, Vec<u32>> = HashMap::new();
        for (i, f) in index.files.iter().enumerate() {
            if f.lang.is_none() {
                continue;
            }
            let name = f.path.rsplit('/').next().unwrap_or(&f.path);
            let stem = strip_ext(name);
            let key = if stem == "__init__" { parent_dir(&f.path).rsplit('/').next().unwrap_or("") } else { stem };
            by_stem_name.entry(key).or_default().push(i as u32);
        }
        let mut dir_suffix: HashMap<String, Vec<&str>> = HashMap::new();
        for d in by_dir.keys() {
            let segs: Vec<&str> = d.split('/').collect();
            for k in 0..segs.len() {
                dir_suffix.entry(segs[k..].join("/")).or_default().push(d);
            }
        }
        for v in dir_suffix.values_mut() {
            v.sort_by_key(|d| (d.len(), *d));
        }
        go_modules.sort_by_key(|(path, _)| std::cmp::Reverse(path.len()));
        Resolver { index, aliases, by_filename, by_stem_path, by_dir, by_stem_name, dir_suffix, js_packages, crates, go_modules }
    }

    fn file(&self, path: &str) -> Option<u32> {
        self.index.path_ix.get(path).copied().filter(|i| self.index.files[*i as usize].lang.is_some())
    }

    pub(super) fn resolve(&self, from: u32, lang: Lang, spec: &str) -> Vec<u32> {
        let path = &self.index.files[from as usize].path;
        let dir = parent_dir(path);
        match lang {
            Lang::TypeScript | Lang::Tsx | Lang::JavaScript => self.resolve_js(dir, spec).into_iter().collect(),
            Lang::Python => self.resolve_python(from, dir, spec).into_iter().collect(),
            Lang::Go => self.resolve_go(spec),
            Lang::Rust => self.resolve_rust(path, spec).into_iter().collect(),
            Lang::Java | Lang::Php | Lang::Kotlin => self.resolve_qualified(dir, spec),
            Lang::C | Lang::Cpp => self.resolve_include(dir, spec).into_iter().collect(),
            Lang::Ruby => self.resolve_ruby(dir, spec).into_iter().collect(),
            Lang::CSharp | Lang::Swift => Vec::new(),
        }
    }

    fn try_js(&self, base: &str) -> Option<u32> {
        const EXTS: [&str; 9] = ["", ".ts", ".tsx", ".js", ".jsx", ".mjs", ".cjs", ".mts", ".d.ts"];
        let mut buf = String::with_capacity(base.len() + 12);
        for e in EXTS {
            buf.clear();
            buf.push_str(base);
            buf.push_str(e);
            if let Some(f) = self.file(&buf) {
                return Some(f);
            }
        }
        // ESM TypeScript imports "./x.js" that point at "./x.ts".
        for (from, to) in [(".js", ".ts"), (".js", ".tsx"), (".jsx", ".tsx"), (".mjs", ".mts")] {
            if let Some(stem) = base.strip_suffix(from) {
                buf.clear();
                buf.push_str(stem);
                buf.push_str(to);
                if let Some(f) = self.file(&buf) {
                    return Some(f);
                }
            }
        }
        for idx in ["index.ts", "index.tsx", "index.js", "index.jsx", "index.mjs"] {
            buf.clear();
            if !base.is_empty() {
                buf.push_str(base);
                buf.push('/');
            }
            buf.push_str(idx);
            if let Some(f) = self.file(&buf) {
                return Some(f);
            }
        }
        None
    }

    fn resolve_js(&self, dir: &str, spec: &str) -> Option<u32> {
        if spec.starts_with('.') {
            return self.try_js(&join(dir, spec));
        }
        if let Some(id) = self.aliases.resolve(dir, spec, |p| self.try_js(p)) {
            return Some(id);
        }
        if let Some(rest) = spec.strip_prefix("@/").or_else(|| spec.strip_prefix("~/")) {
            // Common alias: the nearest ancestor `src/` of the importer, else root.
            let mut d = dir;
            loop {
                let cand = if d.is_empty() { format!("src/{rest}") } else { format!("{d}/src/{rest}") };
                if let Some(f) = self.try_js(&cand) {
                    return Some(f);
                }
                if d.ends_with("/src") || d == "src" {
                    if let Some(f) = self.try_js(&join(d, rest)) {
                        return Some(f);
                    }
                }
                if d.is_empty() {
                    break;
                }
                d = parent_dir(d);
            }
            return self.try_js(rest);
        }
        for (name, pdir) in &self.js_packages {
            if spec == name || spec.strip_prefix(name.as_str()).is_some_and(|rest| rest.starts_with('/')) {
                let sub = spec[name.len()..].trim_start_matches('/');
                let bases: Vec<String> = if sub.is_empty() {
                    vec![join(pdir, "src/index"), join(pdir, "index"), join(pdir, "src/main"), join(pdir, "src")]
                } else {
                    vec![join(pdir, &format!("src/{sub}")), join(pdir, sub)]
                };
                for b in bases {
                    if let Some(f) = self.try_js(&b) {
                        return Some(f);
                    }
                }
            }
        }
        None
    }

    fn resolve_python(&self, from: u32, dir: &str, spec: &str) -> Option<u32> {
        let mut buf = String::with_capacity(dir.len() + spec.len() + 16);
        let mut try_mod = |base: &str| -> Option<u32> {
            for ext in [".py", "/__init__.py", ".pyi"] {
                buf.clear();
                buf.push_str(base);
                buf.push_str(ext);
                if let Some(f) = self.file(&buf) {
                    return Some(f);
                }
            }
            None
        };
        if spec.starts_with('.') {
            let dots = spec.chars().take_while(|c| *c == '.').count();
            let mut d = dir.to_string();
            for _ in 1..dots {
                d = parent_dir(&d).to_string();
            }
            let rest = spec[dots..].replace('.', "/");
            if rest.is_empty() {
                return self.file(&join(&d, "__init__.py"));
            }
            return try_mod(&join(&d, &rest));
        }
        let rel = spec.replace('.', "/");
        // Search roots: repo root, src/, and every ancestor of the importer.
        let mut roots: Vec<String> = vec![String::new(), "src".into()];
        let mut d = dir.to_string();
        while !d.is_empty() {
            roots.push(d.clone());
            d = parent_dir(&d).to_string();
        }
        for r in &roots {
            if let Some(f) = try_mod(&join(r, &rel)) {
                return Some(f);
            }
        }
        // Fall back to a unique suffix match for multi-segment modules.
        if spec.contains('.') {
            let found = self.suffix_stem(&rel);
            if found.len() == 1 {
                return found.first().copied();
            }
            return pick_closest(self.index, from, &found);
        }
        None
    }

    fn suffix_stem(&self, rel: &str) -> Vec<u32> {
        let last = rel.rsplit('/').next().unwrap_or(rel);
        let Some(ids) = self.by_stem_name.get(last) else { return Vec::new() };
        let tail = format!("/{rel}");
        ids.iter()
            .copied()
            .filter(|&id| {
                let stem = strip_ext(&self.index.files[id as usize].path);
                let stem = stem.strip_suffix("/__init__").unwrap_or(stem);
                stem == rel || stem.ends_with(&tail)
            })
            .collect()
    }

    fn resolve_go(&self, spec: &str) -> Vec<u32> {
        // Exact module paths also handle single-directory packages, for which
        // the suffix heuristic below would require too short a match.
        for (module, base) in &self.go_modules {
            let Some(tail) = spec.strip_prefix(module) else { continue };
            let dir = if tail.is_empty() {
                (*base).to_owned()
            } else if let Some(sub) = tail.strip_prefix('/') {
                join(base, sub)
            } else {
                continue;
            };
            if let Some(ids) = self.by_dir.get(dir.as_str()) {
                return ids
                    .iter()
                    .copied()
                    .filter(|&i| {
                        let f = &self.index.files[i as usize];
                        f.lang == Some(Lang::Go) && !f.is_test
                    })
                    .collect();
            }
        }
        let segs: Vec<&str> = spec.split('/').collect();
        if segs.len() < 2 {
            return Vec::new();
        }
        for start in 0..segs.len() - 1 {
            let suffix = segs[start..].join("/");
            let Some(matches) = self.dir_suffix.get(&suffix) else { continue };
            let d = matches[0];
            return self.by_dir[d]
                .iter()
                .copied()
                .filter(|f| {
                    let p = &self.index.files[*f as usize];
                    p.lang == Some(Lang::Go) && !p.is_test
                })
                .take(24)
                .collect();
        }
        Vec::new()
    }

    fn rust_module_dir(path: &str) -> String {
        let dir = parent_dir(path);
        let name = path.rsplit('/').next().unwrap_or(path);
        if matches!(name, "lib.rs" | "main.rs" | "mod.rs") {
            dir.to_string()
        } else {
            join(dir, strip_ext(name))
        }
    }

    fn crate_src(&self, path: &str) -> Option<String> {
        let mut d = parent_dir(path);
        loop {
            let src = if d.ends_with("/src") || d == "src" { Some(d.to_string()) } else { None };
            if let Some(s) = src {
                if self.file(&join(&s, "lib.rs")).is_some() || self.file(&join(&s, "main.rs")).is_some() {
                    return Some(s);
                }
            }
            if d.is_empty() {
                return None;
            }
            d = parent_dir(d);
        }
    }

    fn resolve_rust(&self, path: &str, spec: &str) -> Option<u32> {
        let mut buf = String::with_capacity(path.len() + spec.len() + 16);
        let mut try_mod = |base: &str| -> Option<u32> {
            for ext in [".rs", "/mod.rs"] {
                buf.clear();
                buf.push_str(base);
                buf.push_str(ext);
                if let Some(f) = self.file(&buf) {
                    return Some(f);
                }
            }
            None
        };
        if let Some(m) = spec.strip_prefix("mod:") {
            return try_mod(&join(&Self::rust_module_dir(path), m));
        }
        let head = spec.split("::{").next().unwrap_or(spec);
        let head = head.split(" as ").next().unwrap_or(head).trim();
        let segs: Vec<&str> = head.split("::").filter(|s| !s.is_empty() && *s != "*").collect();
        if segs.is_empty() {
            return None;
        }
        let (base, rest): (String, &[&str]) = match segs[0] {
            "crate" => (self.crate_src(path)?, &segs[1..]),
            "self" => (Self::rust_module_dir(path), &segs[1..]),
            "super" => {
                let mut d = Self::rust_module_dir(path);
                let mut i = 0;
                while i < segs.len() && segs[i] == "super" {
                    d = parent_dir(&d).to_string();
                    i += 1;
                }
                (d, &segs[i..])
            }
            name => (self.crates.get(name)?.clone(), &segs[1..]),
        };
        for k in (1..=rest.len()).rev() {
            if let Some(f) = try_mod(&join(&base, &rest[..k].join("/"))) {
                return Some(f);
            }
        }
        self.file(&join(&base, "lib.rs")).or_else(|| self.file(&join(&base, "main.rs")))
    }

    fn resolve_qualified(&self, dir: &str, spec: &str) -> Vec<u32> {
        let s = spec.trim().trim_start_matches('\\').trim_end_matches(';');
        let s = s.split(" as ").next().unwrap_or(s).trim();
        let segs: Vec<&str> = s.split(['.', '\\']).filter(|x| !x.is_empty()).collect();
        if segs.len() < 2 {
            return Vec::new();
        }
        if *segs.last().unwrap() == "*" {
            let pkg = segs[..segs.len() - 1].join("/");
            if let Some(d) = self.dir_suffix.get(&pkg).and_then(|v| v.first()) {
                return self.by_dir[d].iter().copied().take(24).collect();
            }
            return Vec::new();
        }
        for start in 0..segs.len() - 1 {
            let rel = segs[start..].join("/");
            if let Some(ids) = self.by_stem_path.get(&rel) {
                return ids.clone();
            }
            let found = self.suffix_stem(&rel);
            if !found.is_empty() {
                if found.len() == 1 {
                    return found;
                }
                let _ = dir;
                return found.into_iter().take(1).collect();
            }
        }
        Vec::new()
    }

    fn resolve_include(&self, dir: &str, spec: &str) -> Option<u32> {
        if let Some(f) = self.file(&join(dir, spec)) {
            return Some(f);
        }
        if let Some(f) = self.file(&normalize(spec)) {
            return Some(f);
        }
        let name = spec.rsplit('/').next().unwrap_or(spec);
        let ids = self.by_filename.get(name)?;
        let want = format!("/{}", normalize(spec));
        let cands: Vec<u32> = ids
            .iter()
            .copied()
            .filter(|i| {
                let p = &self.index.files[*i as usize].path;
                p.ends_with(&want) || *p == normalize(spec)
            })
            .collect();
        match cands.len() {
            0 => None,
            1 => Some(cands[0]),
            _ => cands.into_iter().max_by_key(|i| common_prefix(dir, &self.index.files[*i as usize].path)),
        }
    }

    fn resolve_ruby(&self, dir: &str, spec: &str) -> Option<u32> {
        let spec = spec.trim_end_matches(".rb");
        if let Some(f) = self.file(&format!("{}.rb", join(dir, spec))) {
            return Some(f);
        }
        for root in ["lib", "app", ""] {
            if let Some(f) = self.file(&format!("{}.rb", join(root, spec))) {
                return Some(f);
            }
        }
        None
    }
}
