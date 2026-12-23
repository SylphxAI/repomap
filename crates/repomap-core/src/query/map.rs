use super::*;

mod budget;

#[derive(Debug, Serialize)]
pub struct MapResult {
    pub root: String,
    pub files: usize,
    pub code_files: usize,
    pub symbols: usize,
    pub call_edges: usize,
    pub file_edges: usize,
    pub languages: Vec<(String, usize)>,
    pub index_ms: u128,
    pub parsed: usize,
    pub cached: usize,
    pub modules: Vec<ModuleSummary>,
    pub key_files: Vec<KeyFile>,
    pub key_symbols: Vec<KeySymbol>,
    pub entry_points: Vec<String>,
    pub focus: Option<String>,
    pub outline: Vec<Outline>,
    /// Tests, examples, docs and benchmarks, grouped by role (not modules).
    pub aux: Vec<(String, usize)>,
    /// Fixture trees left out of the index until a query targets them.
    pub deferred: Vec<crate::index::DeferredDir>,
    /// Set only when a token budget cut the map (`MapResult::fit_tokens`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub budget: Option<BudgetCut>,
}

/// What a token budget removed from a map, lowest-ranked items first.
#[derive(Debug, Serialize, Default, Clone)]
pub struct BudgetCut {
    pub tokens: usize,
    pub modules: usize,
    pub files: usize,
    pub symbols: usize,
    pub entry_points: usize,
    pub outline_files: usize,
    pub outline_symbols: usize,
}

fn entry_points_line(e: &[String]) -> String {
    if e.is_empty() {
        String::new()
    } else {
        format!("Entry points: {}\n", e.join(", "))
    }
}

fn module_line(m: &ModuleSummary) -> String {
    let mut o = format!("- **{}** ({} files): {}", m.name, m.files, m.key_files.join(", "));
    if !m.key_symbols.is_empty() {
        let _ = write!(o, " | key: {}", m.key_symbols.join(", "));
    }
    if !m.depends_on.is_empty() {
        let _ = write!(o, " | uses: {}", m.depends_on.join(", "));
    }
    o.push('\n');
    o
}

fn key_file_line(f: &KeyFile) -> String {
    format!("- {} ({} symbols, imported by {})\n", f.path, f.symbols, f.imported_by)
}

fn key_symbol_line(s: &KeySymbol) -> String {
    format!("- {} {} — {}:{} ({} callers)\n", s.symbol.kind, s.symbol.name, s.symbol.file, s.symbol.line, s.callers)
}

fn outline_symbol_line(name: &str, kind: &str, line: u32, sig: &str) -> String {
    format!("  {line:>5}  {kind} {name}  `{}`\n", truncate(sig, 100))
}

/// The trailing "omitted" line, or None when nothing was cut.
fn note_text(b: &BudgetCut) -> Option<String> {
    let parts: Vec<String> = [
        (b.modules, "modules"),
        (b.files, "files"),
        (b.symbols, "symbols"),
        (b.entry_points, "entry points"),
        (b.outline_files, "outline files"),
        (b.outline_symbols, "outline symbols"),
    ]
    .iter()
    .filter(|(n, _)| *n > 0)
    .map(|(n, l)| format!("{n} more {l}"))
    .collect();
    if parts.is_empty() {
        return None;
    }
    Some(format!("\n… {} omitted (budget {} tokens; lowest-ranked first)\n", parts.join(", "), b.tokens))
}

/// Cheap token estimate used for `--tokens`: one token per 4 characters, rounded up.
pub fn estimate_tokens(text: &str) -> usize {
    text.chars().count().div_ceil(4)
}

/// One line saying which fixture trees were deferred and how to include them.
pub fn deferred_note(deferred: &[crate::index::DeferredDir]) -> Option<String> {
    if deferred.is_empty() {
        return None;
    }
    let total: usize = deferred.iter().map(|d| d.files).sum();
    let mut dirs: Vec<&crate::index::DeferredDir> = deferred.iter().collect();
    dirs.sort_by_key(|d| std::cmp::Reverse(d.files));
    let shown: Vec<String> = dirs.iter().take(5).map(|d| format!("{} ({})", d.dir, d.files)).collect();
    let more = if dirs.len() > 5 { format!(", +{} more", dirs.len() - 5) } else { String::new() };
    Some(format!(
        "{total} fixture files deferred, not indexed: {}{more}. Target one of these paths (context, impact, map --focus, search --path) to index it on demand, or pass --include-fixtures (REPOMAP_INCLUDE_FIXTURES=1) for all.",
        shown.join(", ")
    ))
}

#[derive(Debug, Serialize)]
pub struct ModuleSummary {
    pub name: String,
    pub files: usize,
    pub key_files: Vec<String>,
    pub key_symbols: Vec<String>,
    pub depends_on: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct KeyFile {
    pub path: String,
    pub rank: f32,
    pub symbols: usize,
    pub imported_by: usize,
}

#[derive(Debug, Serialize)]
pub struct KeySymbol {
    pub symbol: SymRef,
    pub callers: usize,
}

#[derive(Debug, Serialize)]
pub struct Outline {
    pub path: String,
    pub symbols: Vec<(String, &'static str, u32, String)>,
}

pub struct MapOptions {
    pub focus: Option<String>,
    pub limit: usize,
}

impl Index {
    pub fn map(&self, opts: &MapOptions) -> MapResult {
        let focus =
            opts.focus.as_deref().map(|f| f.trim_start_matches("./").trim_matches('/').to_string()).filter(|f| !f.is_empty() && f != ".");
        let in_focus = |path: &str| match &focus {
            Some(f) => path == f || path.starts_with(&format!("{f}/")),
            None => true,
        };
        let code: Vec<u32> = self.code_files().filter(|(_, f)| in_focus(&f.path)).map(|(i, _)| i).collect();
        let mut langs: HashMap<&str, usize> = HashMap::new();
        for &f in &code {
            *langs.entry(self.files[f as usize].lang.unwrap().name()).or_insert(0) += 1;
        }
        let mut languages: Vec<(String, usize)> = langs.into_iter().map(|(k, v)| (k.to_string(), v)).collect();
        languages.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));

        let limit = opts.limit.max(3);
        let mut ranked = code.clone();
        ranked.sort_by(|a, b| self.file_rank[*b as usize].partial_cmp(&self.file_rank[*a as usize]).unwrap());
        let non_test: Vec<u32> = ranked.iter().copied().filter(|f| !self.files[*f as usize].is_test).collect();
        let key_files: Vec<KeyFile> = non_test
            .iter()
            .take(limit)
            .map(|&f| KeyFile {
                path: self.files[f as usize].path.clone(),
                rank: (self.file_rank[f as usize] * 1000.0).round() / 1000.0,
                symbols: self.file_symbols(f).len(),
                imported_by: self.file_in[f as usize].len(),
            })
            .collect();

        let focus_files: HashSet<u32> = code.iter().copied().collect();
        let mut syms: Vec<u32> = (0..self.symbols.len() as u32)
            .filter(|s| {
                let f = self.symbols[*s as usize].file;
                focus_files.contains(&f) && !self.files[f as usize].is_test
            })
            .collect();
        syms.sort_by(|a, b| self.sym_rank[*b as usize].partial_cmp(&self.sym_rank[*a as usize]).unwrap());
        let key_symbols: Vec<KeySymbol> =
            syms.iter().take(limit).map(|&s| KeySymbol { symbol: self.sym_ref(s), callers: self.sym_in[s as usize].len() }).collect();

        // Modules: communities intersecting the focus.
        let mut modules = Vec::new();
        let mut aux: Vec<(String, usize)> = Vec::new();
        for c in &self.communities {
            let files: Vec<u32> = c.files.iter().copied().filter(|f| focus_files.contains(f)).collect();
            if files.is_empty() {
                continue;
            }
            if c.kind != "core" {
                aux.push((c.name.clone(), files.len()));
                continue;
            }
            let mut fs = files.clone();
            fs.sort_by(|a, b| self.file_rank[*b as usize].partial_cmp(&self.file_rank[*a as usize]).unwrap());
            let key_files: Vec<String> = fs.iter().take(4).map(|f| self.files[*f as usize].path.clone()).collect();
            let fset: HashSet<u32> = files.iter().copied().collect();
            let mut ss: Vec<u32> = fs.iter().flat_map(|f| self.file_symbols(*f).map(|s| s as u32)).collect();
            ss.sort_by(|a, b| self.sym_rank[*b as usize].partial_cmp(&self.sym_rank[*a as usize]).unwrap());
            let key_symbols: Vec<String> = ss.iter().take(5).map(|s| self.symbols[*s as usize].qualified()).collect();
            let mut deps: HashMap<u32, f32> = HashMap::new();
            for &f in &files {
                for &e in &self.file_out[f as usize] {
                    let e = &self.file_edges[e as usize];
                    if !fset.contains(&e.to) {
                        let c = self.community[e.to as usize];
                        if c != u32::MAX {
                            *deps.entry(c).or_insert(0.0) += e.weight();
                        }
                    }
                }
            }
            let mut deps: Vec<(u32, f32)> = deps.into_iter().collect();
            deps.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap().then(a.0.cmp(&b.0)));
            modules.push(ModuleSummary {
                name: c.name.clone(),
                files: files.len(),
                key_files,
                key_symbols,
                depends_on: deps.iter().take(4).map(|(c, _)| self.communities[*c as usize].name.clone()).collect(),
            });
        }
        modules.truncate(limit);

        let entry_points: Vec<String> = code
            .iter()
            .copied()
            .filter(|&f| {
                let p = &self.files[f as usize].path;
                let name = p.rsplit('/').next().unwrap_or(p);
                let stem = name.split('.').next().unwrap_or(name);
                !self.files[f as usize].is_test
                    && matches!(stem, "main" | "index" | "cli" | "app" | "server" | "lib" | "__main__" | "manage" | "program" | "Program")
                    && parent_dir(p).split('/').count() <= 3
            })
            .take(limit.min(8))
            .map(|f| self.files[f as usize].path.clone())
            .collect();

        let mut outline = Vec::new();
        if focus.is_some() {
            for &f in ranked.iter().take(limit.max(20)) {
                let mut ss: Vec<usize> = self
                    .file_symbols(f)
                    .filter(|s| self.symbols[*s].parent.is_none_or(|p| self.symbols[p as usize].kind.is_container()))
                    .collect();
                ss.truncate(30);
                outline.push(Outline {
                    path: self.files[f as usize].path.clone(),
                    symbols: ss
                        .into_iter()
                        .map(|s| {
                            let sym = &self.symbols[s];
                            (sym.qualified(), sym.kind.as_str(), sym.start, sym.signature.clone())
                        })
                        .collect(),
                });
            }
        }

        MapResult {
            root: self.root.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(),
            files: self.files.len(),
            code_files: code.len(),
            symbols: self.symbols.len(),
            call_edges: self.sym_edges.len(),
            file_edges: self.file_edges.len(),
            languages,
            index_ms: self.stats.total_ms,
            parsed: self.stats.files_parsed,
            cached: self.stats.files_cached,
            modules,
            key_files,
            key_symbols,
            entry_points,
            focus,
            outline,
            aux,
            deferred: self.deferred.clone(),
            budget: None,
        }
    }
}

impl MapResult {
    /// Trim the map until `text()` is estimated at or under `tokens`. Items leave
    /// lowest-ranked first: outline symbols (down to 3 per file), then outline
    /// files, then key symbols, central files and modules (the longest list gives
    /// up an item first, so they shrink together), then entry points. The header
    /// always stays. Build the map with a generous `limit` so there is enough to
    /// fill the budget. Adds a note when anything was cut. The size is counted
    /// once and each removed line is subtracted, so the cost is linear.
    pub fn fit_tokens(&mut self, tokens: usize) {
        self.budget = None;
        let len = |s: &str| s.chars().count();
        let mut cut = BudgetCut { tokens, ..Default::default() };
        // The outline is always cut before the rest. If the rest already
        // exceeds budget, count the same removals without rendering symbols.
        let outline = std::mem::take(&mut self.outline);
        let mut chars = len(&self.text());
        if !outline.is_empty() && budget::fits(chars, 0, tokens) {
            self.outline = outline;
            chars = len(&self.text());
        } else {
            cut.outline_files = outline.len();
            cut.outline_symbols = outline.iter().map(|f| f.symbols.len().saturating_sub(3)).sum();
        }
        if budget::fits(chars, 0, tokens) {
            return;
        }
        let mut ocur = self.outline.len();
        loop {
            // Formatting the note cannot bring an over-budget map under budget.
            if budget::fits(chars, 0, tokens) && budget::fits(chars, note_text(&cut).map_or(0, |n| len(&n)), tokens) {
                break;
            }
            // Cursor over files still above 3 symbols, from the lowest-ranked end.
            while ocur > 0 && self.outline[ocur - 1].symbols.len() <= 3 {
                ocur -= 1;
            }
            if ocur > 0 {
                let f = &mut self.outline[ocur - 1];
                let (name, kind, line, sig) = f.symbols.pop().unwrap();
                chars -= len(&outline_symbol_line(&name, kind, line, &sig));
                cut.outline_symbols += 1;
            } else if let Some(f) = self.outline.pop() {
                ocur = ocur.min(self.outline.len());
                chars -= len(&format!("{}\n", f.path));
                for (name, kind, line, sig) in &f.symbols {
                    chars -= len(&outline_symbol_line(name, kind, *line, sig));
                }
                if self.outline.is_empty() {
                    chars -= len("\n## Outline\n");
                }
                cut.outline_files += 1;
            } else {
                let (m, f, s) = (self.modules.len(), self.key_files.len(), self.key_symbols.len());
                let most = m.max(f).max(s);
                if most > 0 && s == most {
                    chars -= len(&key_symbol_line(&self.key_symbols.pop().unwrap()));
                    cut.symbols += 1;
                } else if most > 0 && f == most {
                    chars -= len(&key_file_line(&self.key_files.pop().unwrap()));
                    cut.files += 1;
                } else if most > 0 {
                    chars -= len(&module_line(&self.modules.pop().unwrap()));
                    cut.modules += 1;
                } else if !self.entry_points.is_empty() {
                    let before = len(&entry_points_line(&self.entry_points));
                    self.entry_points.pop();
                    chars -= before - len(&entry_points_line(&self.entry_points));
                    cut.entry_points += 1;
                } else {
                    // Only the header is left; nothing was cut, so there is no note.
                    if note_text(&cut).is_none() {
                        return;
                    }
                    break;
                }
            }
        }
        self.budget = note_text(&cut).map(|_| cut);
    }

    pub fn text(&self) -> String {
        let mut o = String::new();
        let scope = self.focus.as_deref().map(|f| format!(" / {f}")).unwrap_or_default();
        let _ = writeln!(o, "# Map of {}{}", self.root, scope);
        let langs: Vec<String> = self.languages.iter().take(6).map(|(l, n)| format!("{l} {n}")).collect();
        let _ = writeln!(
            o,
            "{} code files ({}), {} symbols, {} call edges, {} file dependencies. Indexed in {} ms ({} parsed, {} cached).",
            self.code_files,
            langs.join(", "),
            self.symbols,
            self.call_edges,
            self.file_edges,
            self.index_ms,
            self.parsed,
            self.cached
        );
        o.push_str(&entry_points_line(&self.entry_points));
        let _ = writeln!(o, "\n## Modules");
        for m in &self.modules {
            o.push_str(&module_line(m));
        }
        if !self.aux.is_empty() {
            let parts: Vec<String> = self.aux.iter().map(|(n, c)| format!("{n} ({c} files)")).collect();
            let _ = writeln!(o, "Also: {}", parts.join(", "));
        }
        if let Some(note) = deferred_note(&self.deferred) {
            let _ = writeln!(o, "{note}");
        }
        let _ = writeln!(o, "\n## Most central files");
        for f in &self.key_files {
            o.push_str(&key_file_line(f));
        }
        let _ = writeln!(o, "\n## Most used symbols");
        for s in &self.key_symbols {
            o.push_str(&key_symbol_line(s));
        }
        if !self.outline.is_empty() {
            let _ = writeln!(o, "\n## Outline");
            for f in &self.outline {
                let _ = writeln!(o, "{}", f.path);
                for (name, kind, line, sig) in &f.symbols {
                    o.push_str(&outline_symbol_line(name, kind, *line, sig));
                }
            }
        }
        if let Some(n) = self.budget.as_ref().and_then(note_text) {
            o.push_str(&n);
        }
        o
    }
}
