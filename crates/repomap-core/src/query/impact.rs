use super::*;

#[derive(Debug, Serialize)]
pub struct ImpactResult {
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
        let mut r = self.impact_of(&ts, opts);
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
        let diff = crate::index::git_run(&self.root, &["diff", "--unified=0", "--no-color", "--no-ext-diff", "--end-of-options", base])
            .unwrap_or_default();
        let mut targets: Vec<Target> = Vec::new();
        let mut cur: Option<u32> = None;
        for line in diff.lines() {
            if let Some(p) = line.strip_prefix("+++ ") {
                cur = p.strip_prefix("b/").and_then(|p| self.path_ix.get(p).copied());
                continue;
            }
            if let (Some(f), Some(h)) = (cur, line.strip_prefix("@@ ")) {
                // @@ -a,b +c,d @@
                let plus = h.split_whitespace().find(|t| t.starts_with('+')).unwrap_or("+0");
                let mut it = plus[1..].split(',');
                let start: u32 = it.next().and_then(|v| v.parse().ok()).unwrap_or(0);
                let count: u32 = it.next().and_then(|v| v.parse().ok()).unwrap_or(1);
                let end = start + count.max(1) - 1;
                let hit: Vec<u32> = self
                    .file_symbols(f)
                    .filter(|&s| {
                        let sym = &self.symbols[s];
                        sym.start <= end.max(start) && start.max(1) <= sym.end && !sym.kind.is_container()
                    })
                    .map(|s| s as u32)
                    .collect();
                if hit.is_empty() {
                    let t = Target::File(f);
                    if !targets.contains(&t) {
                        targets.push(t);
                    }
                }
                for s in hit {
                    let t = Target::Symbol(s);
                    if !targets.contains(&t) {
                        targets.push(t);
                    }
                }
            }
        }
        if let Some(untracked) = crate::index::git_run(&self.root, &["ls-files", "--others", "--exclude-standard"]) {
            for p in untracked.lines() {
                if let Some(&f) = self.path_ix.get(p) {
                    targets.push(Target::File(f));
                }
            }
        }
        if targets.is_empty() {
            return Err(format!("no changed code against {base} (git diff is empty or outside indexed files)"));
        }
        Ok(self.impact_of(&targets, opts))
    }

    fn impact_of(&self, targets: &[Target], opts: &ImpactOptions) -> ImpactResult {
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
        let mut tests: Vec<String> = affected_files
            .iter()
            .chain(target_files.iter())
            .filter(|f| self.files[**f as usize].is_test)
            .map(|f| self.files[*f as usize].path.clone())
            .collect();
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
                0 => "no tests reach this".to_string(),
                n => format!("{} to run", plural(n, "test file")),
            }
        );
        for level in by_depth.iter_mut() {
            level.truncate(opts.limit);
        }
        importers.truncate(opts.limit);
        ImpactResult {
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
        let titles = [
            "Direct callers (will break if the contract changes)",
            "Indirect (depth 2)",
            "Indirect (depth 3)",
            "Depth 4",
            "Depth 5",
            "Depth 6",
        ];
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
