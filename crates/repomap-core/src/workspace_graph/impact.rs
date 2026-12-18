use super::*;

#[derive(Debug, Serialize)]
pub struct Dependent {
    pub repo: String,
    pub file: String,
    /// The package the dependent imports (`kind:key`), for a direct cross-repo import.
    pub via: String,
    /// 1 for a file importing the changed repo directly; higher for files
    /// reached through further cross-repo hops.
    pub hop: usize,
}

#[derive(Debug, Default, Serialize)]
pub struct RepoImpact {
    pub direct: Vec<Dependent>,
    /// Files in this repo affected, directly or through its own dependents.
    pub files: Vec<String>,
    pub tests: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct WorkspaceImpact {
    /// The repo the change is in.
    pub home: String,
    /// That repo's own impact, unchanged.
    pub local: ImpactResult,
    /// Other repos affected, by repo name.
    pub repos: BTreeMap<String, RepoImpact>,
    /// Local risk, raised when other repos depend on the change.
    pub risk: &'static str,
}

impl WorkspaceGraph {
    /// Impact of changing `targets` (files or symbols, optionally `repo:`-prefixed;
    /// all in one repo) across the whole workspace.
    pub fn impact(
        &self,
        targets: &[String],
        opts: &ImpactOptions,
    ) -> Result<WorkspaceImpact, String> {
        let mut home = None;
        let mut local_targets = Vec::new();
        for t in targets {
            let (r, local) = self.locate(t)?;
            if *home.get_or_insert(r) != r {
                return Err("targets must be in one repo; run impact once per repo".into());
            }
            local_targets.push(local);
        }
        let home = home.ok_or("no targets")?;
        let idx = &self.members[home].index;
        let local = idx.impact(&local_targets, opts)?;
        let mut start: BTreeSet<u32> = local_targets
            .iter()
            .filter_map(|t| self.file_of(home, t))
            .collect();
        Ok(self.spread(home, local, &mut start, opts))
    }

    /// Impact of the working-tree git diff of the `home` repo (against `base`),
    /// across the workspace.
    pub fn impact_changed(
        &self,
        home: usize,
        base: Option<&str>,
        opts: &ImpactOptions,
    ) -> Result<WorkspaceImpact, String> {
        let idx = &self.members[home].index;
        let local = idx.impact_changed(base, opts)?;
        let mut start: BTreeSet<u32> = local
            .targets
            .iter()
            .filter_map(|l| idx.path_ix.get(label_file(l)).copied())
            .collect();
        Ok(self.spread(home, local, &mut start, opts))
    }

    /// Follow `local`'s affected files, and `start`, across repo boundaries.
    fn spread(
        &self,
        home: usize,
        local: ImpactResult,
        start: &mut BTreeSet<u32>,
        opts: &ImpactOptions,
    ) -> WorkspaceImpact {
        let idx = &self.members[home].index;
        start.extend(
            local
                .files
                .iter()
                .filter_map(|p| idx.path_ix.get(p).copied()),
        );
        let mut visited: HashSet<(usize, u32)> = start.iter().map(|&f| (home, f)).collect();
        let mut frontier: Vec<(usize, u32)> = visited.iter().copied().collect();
        let mut repos: BTreeMap<String, RepoImpact> = BTreeMap::new();
        for hop in 1..=MAX_REPO_HOPS {
            let mut next = Vec::new();
            for (r, f) in frontier {
                for e in self.importers_of(r, f) {
                    if !visited.insert((e.from_repo, e.from_file)) {
                        continue;
                    }
                    let dep = &self.members[e.from_repo];
                    let p = &self.packages[e.package];
                    let path = dep.index.files[e.from_file as usize].path.clone();
                    let entry = repos.entry(dep.name.clone()).or_default();
                    entry.direct.push(Dependent {
                        repo: dep.name.clone(),
                        file: path.clone(),
                        via: format!("{}:{}", p.kind, p.key),
                        hop,
                    });
                    // The dependent's own blast radius inside its repo.
                    next.push((e.from_repo, e.from_file));
                    if let Ok(li) = dep.index.impact(std::slice::from_ref(&path), opts) {
                        entry.tests.extend(li.tests);
                        for lf in li.files.into_iter().chain([path]) {
                            if let Some(&id) = dep.index.path_ix.get(&lf) {
                                if visited.insert((e.from_repo, id)) {
                                    next.push((e.from_repo, id));
                                }
                                if !entry.files.contains(&lf) {
                                    entry.files.push(lf);
                                }
                            }
                        }
                    }
                }
            }
            if next.is_empty() {
                break;
            }
            frontier = next;
        }
        for r in repos.values_mut() {
            r.files.sort();
            r.tests.sort();
            r.tests.dedup();
        }
        let direct: usize = repos.values().map(|r| r.direct.len()).sum();
        let risk = match (local.risk, direct) {
            (r, d) if d >= 10 => bump(r, "high"),
            (r, d) if d >= 3 || repos.len() >= 2 => bump(r, "medium"),
            (r, _) => r,
        };
        WorkspaceImpact {
            home: self.members[home].name.clone(),
            local,
            repos,
            risk,
        }
    }
}

/// The file in an impact target label: a path, or `kind name (path:line)`.
fn label_file(l: &str) -> &str {
    match (l.rfind('('), l.ends_with(')')) {
        (Some(i), true) => l[i + 1..l.len() - 1]
            .rsplit_once(':')
            .map_or(&l[i + 1..l.len() - 1], |(p, _)| p),
        _ => l,
    }
}

fn bump(cur: &'static str, floor: &'static str) -> &'static str {
    let rank = |s: &str| match s {
        "high" => 3,
        "medium" => 2,
        "low" => 1,
        _ => 0,
    };
    if rank(cur) >= rank(floor) {
        cur
    } else {
        floor
    }
}

impl WorkspaceImpact {
    pub fn text(&self) -> String {
        let mut o = format!(
            "# Workspace impact ({} risk; {} in repo `{}`)\n\n",
            self.risk.to_uppercase(),
            self.local.risk,
            self.home
        );
        o.push_str(&self.local.text());
        if self.repos.is_empty() {
            o.push_str("\n\nNo other repo in the workspace depends on this.\n");
            return o;
        }
        let _ = writeln!(o, "\n\n## Other repos affected ({})", self.repos.len());
        for (name, r) in &self.repos {
            let _ = writeln!(
                o,
                "\n### {name}: {} importing file(s), {} affected file(s)",
                r.direct.len(),
                r.files.len()
            );
            for d in &r.direct {
                let _ = writeln!(o, "- {} imports {} (hop {})", d.file, d.via, d.hop);
            }
            if !r.tests.is_empty() {
                let _ = writeln!(o, "Tests to run in {name}: {}", r.tests.join(", "));
            }
        }
        o
    }
}
