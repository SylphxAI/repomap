use super::*;

#[derive(Debug, Serialize)]
pub struct WorkspaceHit {
    pub repo: String,
    pub hit: SearchHit,
    /// Other repos that import the package this hit lives in.
    pub used_by: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct WorkspaceSearch {
    pub query: String,
    pub hits: Vec<WorkspaceHit>,
}

impl WorkspaceGraph {
    /// Search every member and merge by score (BM25 scores come from separate
    /// indexes, so ties between repos are broken by repo order).
    pub fn search(&self, query: &str, opts: &SearchOptions) -> WorkspaceSearch {
        let mut hits = Vec::new();
        for (r, m) in self.members.iter().enumerate() {
            let o = SearchOptions {
                limit: opts.limit,
                path: opts.path.clone(),
                kind: opts.kind.clone(),
                snippet_lines: opts.snippet_lines,
                include_tests: opts.include_tests,
            };
            for hit in m.index.search(query, &o).hits {
                let used_by = m
                    .index
                    .path_ix
                    .get(&hit.file)
                    .map(|&f| {
                        self.importers_of(r, f)
                            .iter()
                            .map(|e| self.members[e.from_repo].name.clone())
                            .collect::<BTreeSet<_>>()
                            .into_iter()
                            .collect()
                    })
                    .unwrap_or_default();
                hits.push(WorkspaceHit {
                    repo: m.name.clone(),
                    hit,
                    used_by,
                });
            }
        }
        hits.sort_by(|a, b| {
            b.hit
                .score
                .partial_cmp(&a.hit.score)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        hits.truncate(opts.limit);
        WorkspaceSearch {
            query: query.to_string(),
            hits,
        }
    }
}

impl WorkspaceSearch {
    pub fn text(&self) -> String {
        let mut o = format!("# Workspace search: {}\n", self.query);
        for h in &self.hits {
            let _ = write!(
                o,
                "\n{}:{}:{}-{} (score {:.2})",
                h.repo, h.hit.file, h.hit.start, h.hit.end, h.hit.score
            );
            if !h.used_by.is_empty() {
                let _ = write!(o, "  [used by {}]", h.used_by.join(", "));
            }
            if let Some(s) = &h.hit.symbol {
                let _ = write!(o, "\n  {} {}", s.kind, s.name);
            }
        }
        o.push('\n');
        o
    }
}
