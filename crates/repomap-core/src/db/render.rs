use super::*;

fn fk_edges(schema: &DbSchema) -> Vec<(usize, usize, usize)> {
    let mut out = Vec::new();
    for (i, t) in schema.tables.iter().enumerate() {
        for (k, fk) in t.foreign_keys.iter().enumerate() {
            let (s, n) = split_name(&fk.ref_table);
            let hit = schema
                .tables
                .iter()
                .position(|x| x.name.eq_ignore_ascii_case(&n) && (s.is_none() || x.schema == s))
                .or_else(|| schema.tables.iter().position(|x| x.aliases.iter().any(|a| a == &n)));
            if let Some(j) = hit {
                out.push((i, j, k));
            }
        }
    }
    out
}

fn col_summary(t: &Table, c: &Column) -> String {
    let mut s = format!("{} {}", c.name, if c.data_type.is_empty() { "?" } else { &c.data_type });
    if c.primary_key {
        s.push_str(" PK");
    } else if !c.nullable {
        s.push_str(" NOT NULL");
    }
    if let Some(fk) = t.foreign_keys.iter().find(|f| f.columns.len() == 1 && f.columns[0].eq_ignore_ascii_case(&c.name)) {
        s.push_str(&format!(" → {}{}", fk.ref_table, fk.ref_columns.first().map(|c| format!(".{c}")).unwrap_or_default()));
    }
    s
}

impl DbSchema {
    pub fn text(&self, focus: Option<&str>) -> String {
        let mut o = String::new();
        if self.tables.is_empty() {
            let _ = writeln!(o, "No database schema found. repomap reads SQL migrations, Prisma, Drizzle, SQLAlchemy, Diesel and Django models, or a live database with --url-env / url_env (Postgres, MySQL, SQLite; read-only).");
            return o;
        }
        let edges = fk_edges(self);
        let mut referenced_by: HashMap<usize, Vec<String>> = HashMap::new();
        for &(i, j, k) in &edges {
            let fk = &self.tables[i].foreign_keys[k];
            referenced_by.entry(j).or_default().push(format!("{}.{}", self.tables[i].key(), fk.columns.join(",")));
        }
        if let Some(name) = focus {
            let Some(t) = self.table(name) else {
                let _ = writeln!(o, "No table `{name}`. Tables: {}", self.tables.iter().map(|t| t.key()).collect::<Vec<_>>().join(", "));
                return o;
            };
            let i = self.tables.iter().position(|x| x.key() == t.key()).unwrap();
            let _ = writeln!(o, "# {} {} ({})", t.kind, t.key(), t.source);
            if !t.aliases.is_empty() {
                let _ = writeln!(o, "Code names: {}", t.aliases.join(", "));
            }
            let _ = writeln!(o, "\n## Columns ({})", t.columns.len());
            for c in &t.columns {
                let _ = writeln!(o, "- {}", col_summary(t, c));
            }
            if !t.indexes.is_empty() {
                let _ = writeln!(o, "\n## Indexes");
                for ix in &t.indexes {
                    let _ = writeln!(
                        o,
                        "- {}{} ({})",
                        if ix.unique { "UNIQUE " } else { "" },
                        if ix.name.is_empty() { "-" } else { &ix.name },
                        ix.columns.join(", ")
                    );
                }
            }
            if let Some(rb) = referenced_by.get(&i) {
                let _ = writeln!(o, "\n## Referenced by ({})", rb.len());
                for r in rb {
                    let _ = writeln!(o, "- {r}");
                }
            }
            if !t.used_by.is_empty() {
                let _ = writeln!(o, "\n## Queried from ({})", t.used_by.len());
                for r in &t.used_by {
                    let _ = writeln!(
                        o,
                        "- {}:{}{} [{}]",
                        r.file,
                        r.line,
                        r.symbol.as_ref().map(|s| format!(" {s}")).unwrap_or_default(),
                        r.via
                    );
                }
            }
            return o;
        }
        let fk_total: usize = self.tables.iter().map(|t| t.foreign_keys.len()).sum();
        let origin = if self.origin == "repo" {
            let sql = self.sources.iter().filter(|s| s.to_ascii_lowercase().ends_with(".sql")).count();
            let other: Vec<&String> = self.sources.iter().filter(|s| !s.to_ascii_lowercase().ends_with(".sql")).collect();
            let mut parts: Vec<String> = Vec::new();
            if sql > 3 {
                parts.push(format!("{sql} SQL migrations"));
            } else {
                parts.extend(self.sources.iter().filter(|s| s.to_ascii_lowercase().ends_with(".sql")).cloned());
            }
            parts.extend(other.iter().take(6).map(|s| s.to_string()));
            format!("from {}", parts.join(", "))
        } else {
            format!("live {}, read-only", self.origin)
        };
        let _ = writeln!(o, "# Database map ({origin})");
        let _ = writeln!(
            o,
            "{} tables, {} foreign keys, {} indexes, {} code references.",
            self.tables.len(),
            fk_total,
            self.tables.iter().map(|t| t.indexes.len()).sum::<usize>(),
            self.tables.iter().map(|t| t.used_by.len()).sum::<usize>()
        );
        for (i, t) in self.tables.iter().enumerate() {
            let _ = writeln!(
                o,
                "\n## {}{} — {} columns ({})",
                t.key(),
                if t.kind == "view" { " (view)" } else { "" },
                t.columns.len(),
                t.source
            );
            let cols: Vec<String> = t.columns.iter().take(14).map(|c| col_summary(t, c)).collect();
            if !cols.is_empty() {
                let _ = writeln!(o, "  {}{}", cols.join(" · "), if t.columns.len() > 14 { " · …" } else { "" });
            }
            if let Some(rb) = referenced_by.get(&i) {
                let _ = writeln!(o, "  referenced by: {}", rb.join(", "));
            }
            if !t.used_by.is_empty() {
                let top: Vec<String> = t
                    .used_by
                    .iter()
                    .take(5)
                    .map(|r| format!("{}:{}{}", r.file, r.line, r.symbol.as_ref().map(|s| format!(" ({s})")).unwrap_or_default()))
                    .collect();
                let _ = writeln!(
                    o,
                    "  queried from: {}{}",
                    top.join(", "),
                    if t.used_by.len() > 5 { format!(" … ({} total)", t.used_by.len()) } else { String::new() }
                );
            }
        }
        o
    }

    /// Graph payload in the same shape as the code map, for the web UI.
    pub fn graph_json(&self, repo: &str, version: &str, web: Option<&str>, commit: Option<&str>) -> Value {
        let n = self.tables.len();
        let edges = fk_edges(self);
        let mut und: BTreeMap<(u32, u32), f32> = BTreeMap::new();
        let mut fe: Vec<crate::index::FileEdge> = Vec::new();
        for &(i, j, _) in &edges {
            if i == j {
                continue;
            }
            let key = if i < j { (i as u32, j as u32) } else { (j as u32, i as u32) };
            *und.entry(key).or_insert(0.0) += 1.0;
            fe.push(crate::index::FileEdge { from: i as u32, to: j as u32, imports: 1, calls: 0 });
        }
        let rank = crate::graph::pagerank(n, &fe);
        let und: Vec<(u32, u32, f32)> = und.into_iter().map(|((a, b), w)| (a, b, w)).collect();
        let raw = crate::graph::louvain(n, &und);
        // Communities: FK clusters; isolated tables share one group.
        let degree: Vec<usize> = (0..n).map(|i| und.iter().filter(|e| e.0 as usize == i || e.1 as usize == i).count()).collect();
        let mut groups: BTreeMap<u32, Vec<usize>> = BTreeMap::new();
        for i in 0..n {
            let key = if degree[i] == 0 { u32::MAX } else { raw[i] };
            groups.entry(key).or_default().push(i);
        }
        let mut ordered: Vec<(u32, Vec<usize>)> = groups.into_iter().collect();
        ordered.sort_by(|a, b| (a.0 == u32::MAX).cmp(&(b.0 == u32::MAX)).then(b.1.len().cmp(&a.1.len())));
        let mut comm = vec![0u32; n];
        let mut communities = Vec::new();
        for (cid, (key, members)) in ordered.iter().enumerate() {
            for &m in members {
                comm[m] = cid as u32;
            }
            let name = if *key == u32::MAX {
                "standalone tables".to_string()
            } else {
                let top = members.iter().max_by(|a, b| rank[**a].partial_cmp(&rank[**b]).unwrap()).copied().unwrap_or(0);
                format!("{} group", self.tables[top].name)
            };
            communities.push(json!({"id": cid, "name": name, "size": members.len(), "kind": "core"}));
        }
        let nodes: Vec<Value> = self
            .tables
            .iter()
            .enumerate()
            .map(|(i, t)| {
                let cols: Vec<Value> = t
                    .columns
                    .iter()
                    .map(|c| {
                        let is_fk = t.foreign_keys.iter().any(|f| f.columns.iter().any(|x| x.eq_ignore_ascii_case(&c.name)));
                        json!([
                            format!("{}: {}", c.name, c.data_type),
                            if c.primary_key {
                                "pk"
                            } else if is_fk {
                                "fk"
                            } else {
                                "column"
                            },
                            0,
                            0,
                            0
                        ])
                    })
                    .collect();
                let (src_file, src_line) =
                    t.source.rsplit_once(':').map(|(f, l)| (f.to_string(), l.parse::<u32>().unwrap_or(0))).unwrap_or((String::new(), 0));
                json!({
                    "p": t.key(),
                    "c": comm[i],
                    "r": (rank.get(i).copied().unwrap_or(0.0) * 10000.0).round() / 10000.0,
                    "l": t.columns.len(),
                    "g": t.kind,
                    "t": false,
                    "s": cols,
                    "q": t.used_by.iter().map(|r| json!([r.file, r.line, r.symbol, r.via])).collect::<Vec<_>>(),
                    "src": [src_file, src_line],
                    "ix": t.indexes.iter().map(|ix| json!([ix.name, ix.columns, ix.unique])).collect::<Vec<_>>(),
                })
            })
            .collect();
        let edge_json: Vec<Value> = edges.iter().filter(|(i, j, _)| i != j).map(|&(i, j, _)| json!([i, j, 1, 0])).collect();
        json!({
            "mode": "db",
            "version": version,
            "repo": repo,
            "web": web,
            "commit": commit,
            "origin": self.origin,
            "stats": {
                "files": n, "code_files": n,
                "symbols": self.tables.iter().map(|t| t.columns.len()).sum::<usize>(),
                "call_edges": self.tables.iter().map(|t| t.used_by.len()).sum::<usize>(),
                "file_edges": edge_json.len(),
                "index_ms": 0,
            },
            "communities": communities,
            "nodes": nodes,
            "edges": edge_json,
        })
    }
}
