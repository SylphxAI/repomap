use super::*;

#[derive(Debug, Serialize)]
pub struct Hop {
    pub from: String,
    pub to: String,
    pub via: &'static str,
    /// `file:line` of the call site or import.
    pub at: String,
}

#[derive(Debug, Serialize)]
pub struct TraceResult {
    pub deferred_files: usize,
    pub deferred_dirs: Vec<String>,
    pub from: String,
    pub to: Option<String>,
    pub found: bool,
    pub level: &'static str,
    pub hops: Vec<Hop>,
    /// Tree mode: (depth, symbol, call-site).
    pub tree: Vec<(usize, SymRef, String)>,
    pub note: Option<String>,
}

pub struct TraceOptions {
    pub direction: Direction,
    pub depth: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Callees,
    Callers,
}

impl Index {
    pub fn trace(&self, from: &str, to: Option<&str>, opts: &TraceOptions) -> Result<TraceResult, String> {
        let (ft, _) = self.resolve(from)?;
        let from_label = self.target_label(ft);
        let Some(to) = to else {
            return Ok(self.trace_tree(ft, from_label, opts));
        };
        let (tt, _) = self.resolve(to)?;
        let to_label = self.target_label(tt);
        let sources = self.symbols_of(ft);
        let targets: HashSet<u32> = self.symbols_of(tt).into_iter().collect();
        if let Some(path) = self.bfs_sym(&sources, &targets, false) {
            return Ok(TraceResult {
                deferred_files: self.deferred_files(),
                deferred_dirs: self.deferred_dirs(),
                from: from_label,
                to: Some(to_label),
                found: true,
                level: "calls",
                hops: path,
                tree: vec![],
                note: None,
            });
        }
        for &id in &sources {
            let Some(refs) = crate::scip::references(self, id, 256) else { continue };
            for r in refs.outgoing {
                let Some(&file) = self.path_ix.get(&r.definition.file) else { continue };
                let Some(to) = self.symbol_at(file, r.definition.line).filter(|i| targets.contains(i)) else { continue };
                return Ok(TraceResult {
                    deferred_files: self.deferred_files(),
                    deferred_dirs: self.deferred_dirs(),
                    from: from_label,
                    to: Some(to_label),
                    found: true,
                    level: "reference",
                    hops: vec![Hop {
                        from: self.target_label(Target::Symbol(id)),
                        to: self.target_label(Target::Symbol(to)),
                        at: format!("{}:{}", r.site.at.file, r.site.at.line),
                        via: "SCIP reference",
                    }],
                    tree: vec![],
                    note: Some("Compiler reference. Call semantics unconfirmed.".into()),
                });
            }
        }
        if let Some(path) = self.bfs_sym(&self.symbols_of(tt), &sources.iter().copied().collect(), false) {
            return Ok(TraceResult {
                deferred_files: self.deferred_files(),
                deferred_dirs: self.deferred_dirs(),
                from: from_label,
                to: Some(to_label),
                found: true,
                level: "calls",
                hops: path,
                tree: vec![],
                note: Some("No path in that direction; this is the reverse path (the target reaches the source).".into()),
            });
        }
        let (a, b) = (self.file_of(ft), self.file_of(tt));
        if let Some(path) = self.bfs_file(a, b) {
            return Ok(TraceResult {
                deferred_files: self.deferred_files(),
                deferred_dirs: self.deferred_dirs(),
                from: from_label,
                to: Some(to_label),
                found: true,
                level: "files",
                hops: path,
                tree: vec![],
                note: Some("No call path; this is the file dependency path.".into()),
            });
        }
        Ok(TraceResult {
            deferred_files: self.deferred_files(),
            deferred_dirs: self.deferred_dirs(),
            from: from_label,
            to: Some(to_label),
            found: false,
            level: "none",
            hops: vec![],
            tree: vec![],
            note: Some("No call or dependency path found (dynamic dispatch, reflection or config wiring may connect them).".into()),
        })
    }

    fn bfs_sym(&self, sources: &[u32], targets: &HashSet<u32>, _undirected: bool) -> Option<Vec<Hop>> {
        let mut prev: HashMap<u32, (u32, u32)> = HashMap::new();
        let mut q: VecDeque<u32> = VecDeque::new();
        let mut seen: HashSet<u32> = HashSet::new();
        for &s in sources {
            if targets.contains(&s) && sources.len() == 1 {
                continue;
            }
            seen.insert(s);
            q.push_back(s);
        }
        while let Some(u) = q.pop_front() {
            if targets.contains(&u) && !sources.contains(&u) {
                let mut hops = Vec::new();
                let mut cur = u;
                while let Some(&(p, e)) = prev.get(&cur) {
                    let edge = &self.sym_edges[e as usize];
                    let caller = &self.symbols[p as usize];
                    hops.push(Hop {
                        from: self.target_label(Target::Symbol(p)),
                        to: self.target_label(Target::Symbol(cur)),
                        via: if edge.kind == EdgeKind::Extends { "extends" } else { "calls" },
                        at: format!("{}:{}", self.files[caller.file as usize].path, edge.line),
                    });
                    cur = p;
                }
                hops.reverse();
                return Some(hops);
            }
            if seen.len() > 200_000 {
                break;
            }
            for &e in &self.sym_out[u as usize] {
                let v = self.sym_edges[e as usize].to;
                if seen.insert(v) {
                    prev.insert(v, (u, e));
                    q.push_back(v);
                }
            }
        }
        None
    }

    fn bfs_file(&self, a: u32, b: u32) -> Option<Vec<Hop>> {
        if a == b {
            return None;
        }
        let mut prev: HashMap<u32, u32> = HashMap::new();
        let mut q = VecDeque::from([a]);
        let mut seen = HashSet::from([a]);
        while let Some(u) = q.pop_front() {
            if u == b {
                let mut hops = Vec::new();
                let mut cur = b;
                while let Some(&p) = prev.get(&cur) {
                    let e = self.file_out[p as usize].iter().map(|&e| &self.file_edges[e as usize]).find(|e| e.to == cur);
                    let via = match e {
                        Some(e) if e.imports > 0 => "imports",
                        _ => "calls into",
                    };
                    hops.push(Hop {
                        from: self.files[p as usize].path.clone(),
                        to: self.files[cur as usize].path.clone(),
                        via,
                        at: self.files[p as usize].path.clone(),
                    });
                    cur = p;
                }
                hops.reverse();
                return Some(hops);
            }
            for &e in &self.file_out[u as usize] {
                let v = self.file_edges[e as usize].to;
                if seen.insert(v) {
                    prev.insert(v, u);
                    q.push_back(v);
                }
            }
        }
        None
    }

    fn trace_tree(&self, t: Target, label: String, opts: &TraceOptions) -> TraceResult {
        let mut tree = Vec::new();
        let mut seen: HashSet<u32> = HashSet::new();
        let mut q: VecDeque<(u32, usize)> = VecDeque::new();
        for s in self.symbols_of(t) {
            seen.insert(s);
            q.push_back((s, 0));
        }
        let depth = opts.depth.clamp(1, 6);
        while let Some((u, d)) = q.pop_front() {
            if d >= depth || tree.len() >= 80 {
                continue;
            }
            let edges = match opts.direction {
                Direction::Callees => &self.sym_out[u as usize],
                Direction::Callers => &self.sym_in[u as usize],
            };
            for &e in edges.iter().take(12) {
                let edge = &self.sym_edges[e as usize];
                let v = if opts.direction == Direction::Callees { edge.to } else { edge.from };
                if !seen.insert(v) {
                    continue;
                }
                let site_file = self.symbols[edge.from as usize].file;
                tree.push((d + 1, self.sym_ref(v), format!("{}:{}", self.files[site_file as usize].path, edge.line)));
                q.push_back((v, d + 1));
            }
        }
        TraceResult {
            deferred_files: self.deferred_files(),
            deferred_dirs: self.deferred_dirs(),
            from: label,
            to: None,
            found: !tree.is_empty(),
            level: if opts.direction == Direction::Callees { "callees" } else { "callers" },
            hops: vec![],
            tree,
            note: None,
        }
    }
}

impl TraceResult {
    pub fn text(&self) -> String {
        let mut o = String::new();
        match &self.to {
            Some(to) => {
                let _ = writeln!(o, "# Trace: {} → {}", self.from, to);
                if let Some(n) = &self.note {
                    let _ = writeln!(o, "{n}");
                }
                for (i, h) in self.hops.iter().enumerate() {
                    if i == 0 {
                        let _ = writeln!(o, "{}", h.from);
                    }
                    let _ = writeln!(o, "  └─ {} ({})\n{}", h.via, h.at, h.to);
                }
            }
            None => {
                let _ = writeln!(o, "# {}: {}", if self.level == "callees" { "Calls from" } else { "Callers of" }, self.from);
                if self.tree.is_empty() {
                    let _ = writeln!(o, "(none resolved)");
                }
                for (d, s, at) in &self.tree {
                    let _ = writeln!(o, "{}{} {} — {}:{} (via {})", "  ".repeat(*d), s.kind, s.name, s.file, s.line, at);
                }
            }
        }
        o.push_str(&deferred_tail(self.deferred_files, &self.deferred_dirs));
        o
    }
}
