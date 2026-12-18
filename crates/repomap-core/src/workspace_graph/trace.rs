use super::*;

#[derive(Debug, Serialize)]
pub struct WorkspaceHop {
    pub from: String,
    pub to: String,
    /// `imports` inside a repo, `cross-repo import` across repos.
    pub via: &'static str,
}

#[derive(Debug, Serialize)]
pub struct WorkspaceTrace {
    pub from: String,
    pub to: Option<String>,
    pub found: bool,
    pub level: &'static str,
    /// The single-repo trace, when it answered the question.
    pub local: Option<TraceResult>,
    /// File-level path across repos, when the repos had to be crossed.
    pub hops: Vec<WorkspaceHop>,
    /// Without `to`: the other-repo files this one reaches or is reached from.
    pub crossings: Vec<WorkspaceHop>,
    pub note: Option<String>,
}

impl WorkspaceGraph {
    /// Local edges plus cross-repo edges, from one file node. `forward`: the
    /// files it depends on; otherwise the files that depend on it.
    fn neighbours(&self, (r, f): (usize, u32), forward: bool) -> Vec<((usize, u32), &'static str)> {
        let idx = &self.members[r].index;
        let mut out = Vec::new();
        let (list, pick): (&Vec<u32>, fn(&crate::index::FileEdge) -> u32) = if forward {
            (&idx.file_out[f as usize], |e| e.to)
        } else {
            (&idx.file_in[f as usize], |e| e.from)
        };
        for &e in list {
            out.push(((r, pick(&idx.file_edges[e as usize])), "imports"));
        }
        if forward {
            for e in self
                .edges
                .iter()
                .filter(|e| e.from_repo == r && e.from_file == f)
            {
                for t in self.package_files(e.package, e.sub.as_ref()) {
                    out.push(((self.packages[e.package].repo, t), "cross-repo import"));
                }
            }
        } else {
            for e in self.importers_of(r, f) {
                out.push(((e.from_repo, e.from_file), "cross-repo import"));
            }
        }
        out
    }

    fn bfs(&self, from: (usize, u32), to: (usize, u32)) -> Option<Vec<WorkspaceHop>> {
        let mut prev: HashMap<Node, (Node, &'static str)> = HashMap::new();
        let mut q = VecDeque::from([from]);
        let mut seen: HashSet<(usize, u32)> = HashSet::from([from]);
        while let Some(n) = q.pop_front() {
            if n == to {
                let mut hops = Vec::new();
                let mut cur = to;
                while let Some(&(p, via)) = prev.get(&cur) {
                    hops.push(WorkspaceHop {
                        from: self.label(p.0, p.1),
                        to: self.label(cur.0, cur.1),
                        via,
                    });
                    cur = p;
                }
                hops.reverse();
                return Some(hops);
            }
            for (m, via) in self.neighbours(n, true) {
                if seen.insert(m) {
                    prev.insert(m, (n, via));
                    q.push_back(m);
                }
            }
        }
        None
    }

    /// Trace from `from` to `to`, or the neighbours of `from` when `to` is
    /// `None`. A path inside one repo is answered by that repo's own trace;
    /// otherwise the search runs over file imports and cross-repo imports.
    pub fn trace(
        &self,
        from: &str,
        to: Option<&str>,
        opts: &TraceOptions,
    ) -> Result<WorkspaceTrace, String> {
        let (fr, fl) = self.locate(from)?;
        let mut t = WorkspaceTrace {
            from: format!("{}:{}", self.members[fr].name, fl),
            to: None,
            found: false,
            level: "none",
            local: None,
            hops: vec![],
            crossings: vec![],
            note: None,
        };
        let Some(to) = to else {
            let local = self.members[fr].index.trace(&fl, None, opts)?;
            if let Some(file) = self.file_of(fr, &fl) {
                let forward = opts.direction == Direction::Callees;
                for (n, via) in self.neighbours((fr, file), forward) {
                    if n.0 != fr {
                        let (a, b) = (self.label(fr, file), self.label(n.0, n.1));
                        t.crossings.push(if forward {
                            WorkspaceHop {
                                from: a,
                                to: b,
                                via,
                            }
                        } else {
                            WorkspaceHop {
                                from: b,
                                to: a,
                                via,
                            }
                        });
                    }
                }
            }
            t.found = true;
            t.level = "calls";
            t.local = Some(local);
            return Ok(t);
        };
        let (tr, tl) = self.locate(to)?;
        t.to = Some(format!("{}:{}", self.members[tr].name, tl));
        if fr == tr {
            if let Ok(local) = self.members[fr].index.trace(&fl, Some(&tl), opts) {
                if local.found {
                    t.found = true;
                    t.level = local.level;
                    t.local = Some(local);
                    return Ok(t);
                }
            }
        }
        let (Some(a), Some(b)) = (self.file_of(fr, &fl), self.file_of(tr, &tl)) else {
            t.note = Some("could not resolve a file for one end".into());
            return Ok(t);
        };
        if let Some(h) = self.bfs((fr, a), (tr, b)) {
            t.found = true;
            t.level = "files";
            t.hops = h;
        } else if let Some(h) = self.bfs((tr, b), (fr, a)) {
            t.found = true;
            t.level = "files";
            t.hops = h;
            t.note = Some("No path in that direction; this is the reverse path (the target reaches the source).".into());
        } else {
            t.note = Some("No import path found, within or across repos (dynamic dispatch, contracts and config wiring are not followed).".into());
        }
        Ok(t)
    }
}

impl WorkspaceTrace {
    pub fn text(&self) -> String {
        let mut o = format!("# Workspace trace: {}", self.from);
        if let Some(to) = &self.to {
            let _ = write!(o, " -> {to}");
        }
        o.push('\n');
        if let Some(l) = &self.local {
            o.push_str(&l.text());
        }
        if !self.hops.is_empty() {
            let _ = writeln!(o, "\nPath ({}):", self.level);
            for h in &self.hops {
                let _ = writeln!(o, "- {} -> {} ({})", h.from, h.to, h.via);
            }
        }
        if !self.crossings.is_empty() {
            o.push_str("\nAcross repos:\n");
            for h in &self.crossings {
                let _ = writeln!(o, "- {} -> {} ({})", h.from, h.to, h.via);
            }
        }
        if let Some(n) = &self.note {
            let _ = writeln!(o, "\n{n}");
        }
        o
    }
}
