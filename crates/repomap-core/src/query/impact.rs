use super::*;

#[derive(Debug, Serialize)]
pub struct ImpactResult {
    pub verification: Option<Verification>,
    pub targets: Vec<String>,
    pub risk: &'static str,
    pub summary: String,
    /// depth -> affected symbols with the call site that links them.
    pub by_depth: Vec<Vec<Site>>,
    pub files: Vec<String>,
    pub modules: Vec<String>,
    pub tests: Vec<String>,
    pub importers: Vec<String>,
    /// Fixture files left out of the index, and the trees they sit in.
    pub deferred_files: usize,
    pub deferred_dirs: Vec<String>,
    /// Set while fixture files are deferred: the risk covers indexed code only.
    pub risk_caveat: Option<String>,
}

impl Index {
    pub fn deferred_files(&self) -> usize {
        self.deferred.iter().map(|d| d.files).sum()
    }

    pub fn deferred_dirs(&self) -> Vec<String> {
        self.deferred.iter().map(|d| d.dir.clone()).collect()
    }

    /// A trailing note when fixture trees were left out of this index.
    pub fn not_analysed_note(&self) -> String {
        if self.deferred.is_empty() {
            return String::new();
        }
        format!(
            "
Not analysed: {} fixture files in {} (target the dir or pass --include-fixtures).",
            self.deferred_files(),
            self.deferred_dirs().join(", ")
        )
    }
}

pub struct ImpactOptions {
    pub depth: usize,
    pub limit: usize,
}

impl Default for ImpactOptions {
    fn default() -> Self {
        Self { depth: 3, limit: 30 }
    }
}

impl Index {
    pub fn impact(&self, targets: &[String], opts: &ImpactOptions) -> Result<ImpactResult, String> {
        let mut ts = Vec::new();
        for t in targets {
            ts.push(self.resolve(t)?.0);
        }
        let mut r = self.impact_of(&ts, opts, vec![], false);
        // A target that names a deferred tree has callers we cannot see.
        let hidden = |t: &String| {
            let t = t.trim().trim_start_matches("./");
            self.deferred.iter().any(|d| t.contains(d.dir.as_str()))
        };
        if !self.deferred.is_empty() && targets.iter().any(hidden) {
            r.risk = "unknown";
        }
        Ok(r)
    }

    /// Impact of the working-tree diff against `base` (default HEAD).
    pub fn impact_changed(&self, base: Option<&str>, opts: &ImpactOptions) -> Result<ImpactResult, String> {
        let base = crate::index::check_ref(base.unwrap_or("HEAD"))?;
        self.impact_against(base, &verify::base_tree(&self.root, base)?, opts)
    }

    /// For a fresh review, read the Git tree while the workspace refreshes.
    /// Resolve the ref only once; subsequent reads use the listed object IDs.
    pub fn review_changed(
        root: &std::path::Path,
        base: Option<&str>,
        opts: &ImpactOptions,
        load: impl FnOnce() -> Result<std::sync::Arc<Index>, String>,
    ) -> Result<ImpactResult, String> {
        let base = crate::index::check_ref(base.unwrap_or("HEAD"))?;
        let root = root.canonicalize().map_err(|e| e.to_string())?;
        std::thread::scope(|scope| {
            let listing = scope.spawn(|| verify::base_tree(&root, base));
            let index = load()?;
            if index.root != root {
                return Err("indexed root differs from Git tree root".into());
            }
            let bytes = listing.join().map_err(|_| "Git tree worker failed")??;
            index.impact_against(base, &bytes, opts)
        })
    }

    /// Select tests without constructing a symbol graph for fixture-only edits.
    pub fn changed_tests(
        root: &std::path::Path,
        base: Option<&str>,
        opts: &ImpactOptions,
        load: impl FnOnce() -> Result<std::sync::Arc<Index>, String>,
    ) -> Result<Vec<String>, String> {
        let base = crate::index::check_ref(base.unwrap_or("HEAD"))?;
        let root = root.canonicalize().map_err(|e| e.to_string())?;
        let bytes = verify::base_tree(&root, base)?;
        if let Some(tests) = fixtures::select(&root, &bytes) {
            return Ok(tests);
        }
        let index = load()?;
        if index.root != root {
            return Err("indexed root differs from Git tree root".into());
        }
        Ok(index.impact_against(base, &bytes, opts)?.tests)
    }

    fn impact_against(&self, base: &str, tree_bytes: &[u8], opts: &ImpactOptions) -> Result<ImpactResult, String> {
        let (targets, verification, fixtures) = self.changes(tree_bytes)?;
        if targets.is_empty() && verification.removed.is_empty() {
            return Err(format!("no changed code against {base} (git diff is empty or outside indexed files)"));
        }
        let only = fixtures.only() && verification.removed.is_empty();
        let has_fixture = fixtures.any();
        let tests = if has_fixture {
            fixtures.tests(&self.root, &self.files.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(), |p| {
                self.verified_source(self.path_ix[p]).map_err(|e| e.to_string())
            })?
        } else {
            vec![]
        };
        let mut out = self.impact_of(&targets, opts, tests, only);
        if has_fixture {
            out.summary.push_str(" Static pytest recommendations only; dynamic requests and collection may differ. Always run CI.");
            if out.risk == "low" {
                out.risk = "unknown";
            }
        }
        for d in &verification.diagnostics {
            if self.path_ix.get(&d.file).is_some_and(|&id| self.test_target(&self.files[id as usize])) {
                out.tests.push(d.file.clone());
            }
        }
        out.tests.sort();
        out.tests.dedup();
        out.targets.extend(verification.removed.iter().cloned());
        if !verification.diagnostics.is_empty() {
            out.risk = "high";
        } else if !verification.incomplete.is_empty() && out.risk != "high" {
            out.risk = "unknown";
        }
        out.verification = Some(verification);
        Ok(out)
    }

    fn impact_of(&self, targets: &[Target], opts: &ImpactOptions, mut tests: Vec<String>, fixture_only: bool) -> ImpactResult {
        let mut seen: HashSet<u32> = HashSet::new();
        let mut frontier: Vec<u32> = Vec::new();
        let mut target_files: HashSet<u32> = HashSet::new();
        for &t in targets {
            target_files.insert(self.file_of(t));
            for s in self.symbols_of(t) {
                if seen.insert(s) {
                    frontier.push(s);
                }
            }
        }
        let depth = opts.depth.clamp(1, 6);
        let mut by_depth: Vec<Vec<Site>> = Vec::new();
        let mut affected_files: HashSet<u32> = HashSet::new();
        let mut total = 0usize;
        for _ in 0..depth {
            let mut next = Vec::new();
            let mut level = Vec::new();
            for &u in &frontier {
                if let Some(refs) = crate::scip::references(self, u, opts.limit) {
                    for r in refs.incoming {
                        let Some(&file) = self.path_ix.get(&r.at.file) else { continue };
                        affected_files.insert(file);
                        if let Some(s) = self.symbol_at(file, r.at.line).filter(|s| seen.insert(*s)) {
                            level.push(Site { symbol: self.sym_ref(s), at: r.at.line, via: "SCIP reference" });
                            next.push(s);
                        }
                    }
                }
                for &e in &self.sym_in[u as usize] {
                    let edge = &self.sym_edges[e as usize];
                    if seen.insert(edge.from) {
                        next.push(edge.from);
                        affected_files.insert(self.symbols[edge.from as usize].file);
                        level.push(Site {
                            symbol: self.sym_ref(edge.from),
                            at: edge.line,
                            via: if edge.kind == EdgeKind::Extends { "extends" } else { "calls" },
                        });
                    }
                }
            }
            total += level.len();
            level.sort_by(|a, b| (a.symbol.file.as_str(), a.at).cmp(&(b.symbol.file.as_str(), b.at)));
            if level.is_empty() {
                break;
            }
            by_depth.push(level);
            frontier = next;
        }
        // File-level importers of target files (catches re-exports and
        // module-level use that call resolution cannot see).
        let mut importers: Vec<String> = Vec::new();
        for &f in &target_files {
            for &e in &self.file_in[f as usize] {
                let from = self.file_edges[e as usize].from;
                if !target_files.contains(&from) {
                    affected_files.insert(from);
                    let p = self.files[from as usize].path.clone();
                    if !importers.contains(&p) {
                        importers.push(p);
                    }
                }
            }
        }
        importers.sort();
        if !fixture_only {
            tests.extend(self.test_consumers(affected_files.iter().chain(&target_files).copied()));
        }
        tests.sort();
        tests.dedup();
        let mut modules: Vec<String> = affected_files
            .iter()
            .chain(target_files.iter())
            .map(|f| self.community_name(*f).to_string())
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();
        modules.sort();
        let direct = by_depth.first().map_or(0, |v| v.len());
        let max_rank = targets.iter().flat_map(|t| self.symbols_of(*t)).map(|s| self.sym_rank[s as usize]).fold(0f32, f32::max);
        let hot = {
            let mut r: Vec<f32> = self.sym_rank.clone();
            r.sort_by(|a, b| b.partial_cmp(a).unwrap());
            let cut = r.get(r.len() / 50).copied().unwrap_or(f32::MAX);
            max_rank >= cut && max_rank > 0.0
        };
        let risk = if direct >= 20 || total >= 60 || modules.len() >= 6 || (hot && direct >= 5) {
            "high"
        } else if direct >= 5 || total >= 15 || modules.len() >= 3 || importers.len() >= 10 {
            "medium"
        } else {
            "low"
        };
        let mut files: Vec<String> = affected_files.iter().map(|f| self.files[*f as usize].path.clone()).collect();
        files.sort();
        let summary = format!(
            "{}, {} affected in total across {} and {}; {} importing the changed files; {}.",
            plural(direct, "direct caller"),
            plural(total, "symbol"),
            plural(files.len(), "file"),
            plural(modules.len(), "module"),
            plural(importers.len(), "file"),
            match tests.len() {
                0 if !self.deferred.is_empty() => format!(
                    "no indexed tests reach this; {} fixture files in {} were not analysed (callers there are not shown; target the dir or pass --include-fixtures)",
                    self.deferred_files(),
                    self.deferred_dirs().join(", ")
                ),
                0 if fixture_only => "no static fixture requests found".into(),
                0 => "no tests reach this".to_string(),
                n => format!("{} to run", plural(n, "test file")),
            }
        );
        for level in by_depth.iter_mut() {
            level.truncate(opts.limit);
        }
        importers.truncate(opts.limit);
        ImpactResult {
            verification: None,
            targets: targets.iter().map(|t| self.target_label(*t)).take(30).collect(),
            risk,
            summary,
            by_depth,
            files,
            modules,
            tests,
            importers,
            deferred_files: self.deferred_files(),
            deferred_dirs: self.deferred_dirs(),
            risk_caveat: (!self.deferred.is_empty())
                .then(|| format!("indexed code only; {} fixture files not analysed", self.deferred_files())),
        }
    }
}

impl ImpactResult {
    pub fn text(&self) -> String {
        let mut o = String::new();
        match &self.risk_caveat {
            Some(c) => {
                let _ = writeln!(o, "# Impact ({} risk; {c})", self.risk.to_uppercase());
            }
            None => {
                let _ = writeln!(o, "# Impact ({} risk)", self.risk.to_uppercase());
            }
        }
        let _ = writeln!(o, "Changing: {}", self.targets.join("; "));
        let _ = writeln!(o, "{}", self.summary);
        if self.deferred_files > 0 {
            let _ = writeln!(o, "\n## Not analysed\n{} fixture files in {} (callers there are not shown; target the dir or pass --include-fixtures); the risk above excludes them.", self.deferred_files, self.deferred_dirs.join(", "));
        }
        if let Some(v) = &self.verification {
            let _ = writeln!(o, "Structural review: {} calls checked, {} checks skipped", v.checked_calls, v.skipped);
            let notes = v.incomplete.iter().chain(&v.python_calls);
            let omitted = (v.python_calls.len() + v.incomplete.len()).saturating_sub(20);
            for d in v.diagnostics.iter().chain(notes.take(20)) {
                let _ = write!(o, "- {}:{}", d.file, d.line);
                if let Some(column) = d.column {
                    let _ = write!(o, ":{column}");
                }
                let _ = writeln!(o, " {} {}", d.kind, d.detail);
            }
            if omitted > 0 {
                let _ = writeln!(o, "{omitted} more Python review notes (see JSON)");
            }
        }
        let titles =
            ["Direct callers (graph, not confirmed breaks)", "Indirect (depth 2)", "Indirect (depth 3)", "Depth 4", "Depth 5", "Depth 6"];
        for (i, level) in self.by_depth.iter().enumerate() {
            let _ = writeln!(o, "\n## {}", titles[i.min(5)]);
            for s in level {
                let _ = writeln!(o, "- {} {} — {}:{}", s.symbol.kind, s.symbol.name, s.symbol.file, s.at);
            }
        }
        if !self.importers.is_empty() {
            let _ = writeln!(o, "\n## Importing files");
            for p in &self.importers {
                let _ = writeln!(o, "- {p}");
            }
        }
        if !self.modules.is_empty() {
            let _ = writeln!(o, "\n## Modules touched\n{}", self.modules.join(", "));
        }
        if !self.tests.is_empty() {
            let _ = writeln!(o, "\n## Tests to run");
            for t in &self.tests {
                let _ = writeln!(o, "- {t}");
            }
        }
        o
    }
}
