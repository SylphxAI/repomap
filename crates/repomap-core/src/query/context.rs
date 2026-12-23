use super::*;

#[derive(Debug, Serialize)]
pub struct ContextResult {
    pub deferred_files: usize,
    pub deferred_dirs: Vec<String>,
    pub target: String,
    pub module: String,
    pub symbol: Option<SymRef>,
    pub signature: Option<String>,
    pub code: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scip: Option<crate::scip::References>,
    pub callers: Vec<Site>,
    pub callees: Vec<Site>,
    pub subtypes: Vec<SymRef>,
    pub members: Vec<SymRef>,
    pub imports: Vec<String>,
    pub imported_by: Vec<String>,
    pub tests: Vec<String>,
    pub alternatives: Vec<String>,
    pub lines: Option<u32>,
    pub language: Option<String>,
}

pub struct ContextOptions {
    pub code_lines: usize,
    pub limit: usize,
}

impl Default for ContextOptions {
    fn default() -> Self {
        Self { code_lines: 60, limit: 25 }
    }
}

impl Index {
    pub fn context(&self, target: &str, opts: &ContextOptions) -> Result<ContextResult, String> {
        let (t, alts) = self.resolve(target)?;
        let alternatives = alts.into_iter().map(|a| self.target_label(a)).collect();
        match t {
            Target::Symbol(s) => Ok(self.symbol_context(s, alternatives, opts)),
            Target::File(f) => Ok(self.file_context(f, alternatives, opts)),
        }
    }

    fn symbol_context(&self, s: u32, alternatives: Vec<String>, opts: &ContextOptions) -> ContextResult {
        let sym = &self.symbols[s as usize];
        let mut callers: Vec<Site> = Vec::new();
        let mut subtypes = Vec::new();
        for &e in &self.sym_in[s as usize] {
            let e = &self.sym_edges[e as usize];
            match e.kind {
                EdgeKind::Calls => callers.push(Site { symbol: self.sym_ref(e.from), at: e.line, via: "call" }),
                EdgeKind::Extends => subtypes.push(self.sym_ref(e.from)),
            }
        }
        // Include callers of the members for containers (class-level usage).
        let callees: Vec<Site> = self.sym_out[s as usize]
            .iter()
            .map(|&e| {
                let e = &self.sym_edges[e as usize];
                Site { symbol: self.sym_ref(e.to), at: e.line, via: if e.kind == EdgeKind::Extends { "extends" } else { "call" } }
            })
            .collect();
        let members: Vec<SymRef> =
            self.file_symbols(sym.file).filter(|i| self.symbols[*i].parent == Some(s)).map(|i| self.sym_ref(i as u32)).collect();
        let code = if opts.code_lines > 0 {
            let end = sym.end.min(sym.start + opts.code_lines as u32 - 1);
            self.read_lines(sym.file, sym.start, end).map(|c| {
                if end < sym.end {
                    format!("{c}\n... ({} more lines)", sym.end - end)
                } else {
                    c
                }
            })
        } else {
            None
        };
        let tests = self.tests_calling(s);
        callers.sort_by(|a, b| (a.symbol.file.as_str(), a.at).cmp(&(b.symbol.file.as_str(), b.at)));
        callers.truncate(opts.limit);
        let mut callees = callees;
        callees.truncate(opts.limit);
        ContextResult {
            deferred_files: self.deferred_files(),
            deferred_dirs: self.deferred_dirs(),
            target: self.target_label(Target::Symbol(s)),
            module: self.community_name(sym.file).to_string(),
            symbol: Some(self.sym_ref(s)),
            signature: Some(sym.signature.clone()),
            scip: crate::scip::references(self, s, opts.limit),
            code,
            callers,
            callees,
            subtypes,
            members,
            imports: Vec::new(),
            imported_by: Vec::new(),
            tests,
            alternatives,
            lines: None,
            language: self.files[sym.file as usize].lang.map(|l| l.name().to_string()),
        }
    }

    fn file_context(&self, f: u32, alternatives: Vec<String>, opts: &ContextOptions) -> ContextResult {
        let file = &self.files[f as usize];
        let imports: Vec<String> =
            self.file_out[f as usize].iter().map(|&e| self.files[self.file_edges[e as usize].to as usize].path.clone()).collect();
        let mut imported_by: Vec<(String, f32)> = self.file_in[f as usize]
            .iter()
            .map(|&e| {
                let e = &self.file_edges[e as usize];
                (self.files[e.from as usize].path.clone(), e.weight())
            })
            .collect();
        imported_by.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap().then(a.0.cmp(&b.0)));
        let members: Vec<SymRef> = self
            .file_symbols(f)
            .filter(|i| self.symbols[*i].parent.is_none_or(|p| self.symbols[p as usize].kind.is_container()))
            .map(|i| self.sym_ref(i as u32))
            .take(opts.limit * 4)
            .collect();
        let mut callers: Vec<Site> = Vec::new();
        for s in self.file_symbols(f) {
            for &e in &self.sym_in[s] {
                let e = &self.sym_edges[e as usize];
                if self.symbols[e.from as usize].file != f {
                    callers.push(Site { symbol: self.sym_ref(e.from), at: e.line, via: "call" });
                }
            }
        }
        callers.sort_by(|a, b| (a.symbol.file.as_str(), a.at).cmp(&(b.symbol.file.as_str(), b.at)));
        callers.dedup_by(|a, b| a.symbol.name == b.symbol.name && a.symbol.file == b.symbol.file);
        callers.truncate(opts.limit);
        let syms: Vec<u32> = self.file_symbols(f).map(|s| s as u32).collect();
        ContextResult {
            deferred_files: self.deferred_files(),
            deferred_dirs: self.deferred_dirs(),
            target: file.path.clone(),
            module: self.community_name(f).to_string(),
            symbol: None,
            signature: None,
            scip: None,
            code: None,
            callers,
            callees: Vec::new(),
            subtypes: Vec::new(),
            members,
            imports: imports.into_iter().take(opts.limit).collect(),
            imported_by: imported_by.into_iter().take(opts.limit).map(|(p, _)| p).collect(),
            tests: self.tests_for(&[f], &syms),
            alternatives,
            lines: Some(file.lines),
            language: file.lang.map(|l| l.name().to_string()),
        }
    }

    /// Test files whose symbols reach `s` within three call hops.
    fn tests_calling(&self, s: u32) -> Vec<String> {
        let mut seen: HashSet<u32> = HashSet::from([s]);
        let mut frontier = vec![s];
        let mut out: Vec<String> = Vec::new();
        for _ in 0..3 {
            let mut next = Vec::new();
            for u in frontier {
                for &e in &self.sym_in[u as usize] {
                    let from = self.sym_edges[e as usize].from;
                    if seen.insert(from) {
                        next.push(from);
                        let f = &self.files[self.symbols[from as usize].file as usize];
                        if self.test_target(f) && !out.contains(&f.path) {
                            out.push(f.path.clone());
                        }
                    }
                }
            }
            frontier = next;
        }
        out.sort();
        out.truncate(20);
        out
    }

    /// Test files that import the files or call the symbols.
    fn tests_for(&self, files: &[u32], syms: &[u32]) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        let mut push = |f: u32| {
            let file = &self.files[f as usize];
            if self.test_target(file) && !out.contains(&file.path) {
                out.push(file.path.clone());
            }
        };
        for &f in files {
            for &e in &self.file_in[f as usize] {
                push(self.file_edges[e as usize].from);
            }
        }
        for &s in syms {
            for &e in &self.sym_in[s as usize] {
                push(self.symbols[self.sym_edges[e as usize].from as usize].file);
            }
        }
        out.sort();
        out.truncate(20);
        out
    }
}

impl ContextResult {
    pub fn text(&self) -> String {
        let mut o = String::new();
        let _ = writeln!(o, "# {}", self.target);
        let mut meta = vec![format!("module: {}", self.module)];
        if let Some(l) = &self.language {
            meta.push(l.clone());
        }
        if let Some(n) = self.lines {
            meta.push(format!("{n} lines"));
        }
        let _ = writeln!(o, "{}", meta.join(" · "));
        if !self.alternatives.is_empty() {
            let _ = writeln!(o, "Also matches: {}", self.alternatives.join("; "));
        }
        if let (Some(code), Some(sym)) = (&self.code, &self.symbol) {
            let _ = writeln!(o, "\n```\n{}\n```", number(code, sym.line));
        }
        let site = |o: &mut String, title: &str, v: &[Site], caller: bool| {
            if v.is_empty() {
                return;
            }
            let _ = writeln!(o, "\n## {} ({})", title, v.len());
            for s in v {
                if caller {
                    let _ = writeln!(o, "- {} {} — {}:{}", s.symbol.kind, s.symbol.name, s.symbol.file, s.at);
                } else {
                    let _ = writeln!(o, "- {} {} — {}:{} (at line {})", s.symbol.kind, s.symbol.name, s.symbol.file, s.symbol.line, s.at);
                }
            }
        };
        site(&mut o, "Called by", &self.callers, true);
        site(&mut o, "Calls", &self.callees, false);
        if let Some(scip) = &self.scip {
            o.push_str(&scip.render());
        }
        let list = |o: &mut String, title: &str, v: &[SymRef]| {
            if v.is_empty() {
                return;
            }
            let _ = writeln!(o, "\n## {} ({})", title, v.len());
            for s in v {
                let _ = writeln!(o, "- {} {} — {}:{}", s.kind, s.name, s.file, s.line);
            }
        };
        list(&mut o, "Subtypes / implementations", &self.subtypes);
        list(&mut o, if self.symbol.is_some() { "Members" } else { "Symbols" }, &self.members);
        let paths = |o: &mut String, title: &str, v: &[String]| {
            if v.is_empty() {
                return;
            }
            let _ = writeln!(o, "\n## {} ({})", title, v.len());
            for p in v {
                let _ = writeln!(o, "- {p}");
            }
        };
        paths(&mut o, "Imports", &self.imports);
        paths(&mut o, "Imported by", &self.imported_by);
        paths(&mut o, "Tests", &self.tests);
        o.push_str(&deferred_tail(self.deferred_files, &self.deferred_dirs));
        o
    }
}
